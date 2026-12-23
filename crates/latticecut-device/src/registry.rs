use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;

use crate::{check_params, Device, DeviceError, DeviceInfo, Driver, ParamValues, Result};

/// How long [`DriverRegistry::discover`] waits for each driver.
pub const DISCOVER_TIMEOUT: Duration = Duration::from_secs(20);

/// The set of drivers the app knows about.
#[derive(Clone, Default)]
pub struct DriverRegistry {
    drivers: Vec<Arc<dyn Driver>>,
}

impl DriverRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a driver. A later driver with the same id replaces the earlier one.
    pub fn register(&mut self, driver: impl Driver + 'static) {
        self.drivers.retain(|d| d.id() != driver.id());
        self.drivers.push(Arc::new(driver));
    }

    /// Adds a driver the caller keeps a reference to. A later driver with
    /// the same id replaces the earlier one.
    pub fn register_shared(&mut self, driver: Arc<dyn Driver>) {
        self.drivers.retain(|d| d.id() != driver.id());
        self.drivers.push(driver);
    }

    /// Registered drivers, in registration order.
    pub fn drivers(&self) -> &[Arc<dyn Driver>] {
        &self.drivers
    }

    /// Looks up a driver by id.
    pub fn get(&self, id: &str) -> Option<Arc<dyn Driver>> {
        self.drivers.iter().find(|d| d.id() == id).cloned()
    }

    /// Asks every driver for devices, all at once. Each driver finds its own
    /// devices; one that fails, or takes longer than [`DISCOVER_TIMEOUT`],
    /// contributes nothing and its error is returned alongside its id.
    /// Devices come back in driver registration order.
    pub async fn discover(&self) -> (Vec<DeviceInfo>, Vec<(String, DeviceError)>) {
        self.discover_within(DISCOVER_TIMEOUT).await
    }

    /// [`DriverRegistry::discover`] with a given per-driver time limit.
    pub async fn discover_within(
        &self,
        limit: Duration,
    ) -> (Vec<DeviceInfo>, Vec<(String, DeviceError)>) {
        let searches = self.drivers.iter().map(|driver| async move {
            let result = match tokio::time::timeout(limit, driver.discover()).await {
                Ok(result) => result,
                Err(_) => Err(DeviceError::Device(format!(
                    "device search timed out after {} s",
                    limit.as_secs_f64()
                ))),
            };
            (driver.id().to_owned(), result)
        });
        let mut found = Vec::new();
        let mut errors = Vec::new();
        for (id, result) in join_all(searches).await {
            match result {
                Ok(devices) => found.extend(devices),
                Err(e) => errors.push((id, e)),
            }
        }
        (found, errors)
    }

    /// Connects to `info` with the driver that found it.
    ///
    /// # Errors
    ///
    /// [`DeviceError::UnknownDriver`] if no driver matches,
    /// [`DeviceError::MissingParam`] if a required parameter is empty, or any
    /// error from the driver.
    pub async fn connect(
        &self,
        info: &DeviceInfo,
        params: &ParamValues,
    ) -> Result<Box<dyn Device>> {
        let driver = self
            .get(&info.driver)
            .ok_or_else(|| DeviceError::UnknownDriver(info.driver.clone()))?;
        check_params(&driver.connection_params(), params)?;
        driver.connect(info, params).await
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;
    use crate::ParamSpec;

    /// A driver that finds one device after `delay`.
    struct Slow {
        id: &'static str,
        delay: Duration,
    }

    #[async_trait]
    impl Driver for Slow {
        fn id(&self) -> &str {
            self.id
        }

        fn display_name(&self) -> &str {
            self.id
        }

        async fn discover(&self) -> Result<Vec<DeviceInfo>> {
            tokio::time::sleep(self.delay).await;
            Ok(vec![DeviceInfo {
                driver: self.id.into(),
                id: "1".into(),
                label: self.id.into(),
            }])
        }

        fn connection_params(&self) -> Vec<ParamSpec> {
            Vec::new()
        }

        async fn connect(&self, _: &DeviceInfo, _: &ParamValues) -> Result<Box<dyn Device>> {
            Err(DeviceError::Unsupported("connect".into()))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn discovery_runs_drivers_together_and_times_out_slow_ones() {
        let mut registry = DriverRegistry::new();
        let secs = Duration::from_secs;
        registry.register(Slow {
            id: "hung",
            delay: secs(3600),
        });
        registry.register(Slow {
            id: "a",
            delay: secs(4),
        });
        registry.register(Slow {
            id: "b",
            delay: secs(3),
        });
        let start = tokio::time::Instant::now();
        let (found, errors) = registry.discover_within(secs(5)).await;
        // Concurrent: the whole search takes the time limit, not the sum.
        assert_eq!(start.elapsed(), secs(5));
        let ids: Vec<_> = found.iter().map(|d| d.driver.as_str()).collect();
        assert_eq!(ids, ["a", "b"], "registration order");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "hung");
    }
}
