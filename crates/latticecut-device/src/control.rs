use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};

use crate::{DeviceError, Result};

/// Creates a linked pair: the UI keeps the [`JobHandle`], the device gets the
/// [`JobControl`].
pub fn job_control() -> (JobHandle, JobControl) {
    let (confirm_tx, confirm_rx) = mpsc::unbounded_channel();
    let (abort_tx, abort_rx) = watch::channel(false);
    (
        JobHandle {
            confirm_tx,
            abort_tx: Arc::new(abort_tx),
        },
        JobControl {
            confirm_rx,
            abort_rx,
        },
    )
}

/// The UI's side of a running job: answers prompts and aborts.
///
/// Dropping every clone of the handle aborts the job.
#[derive(Debug, Clone)]
pub struct JobHandle {
    confirm_tx: mpsc::UnboundedSender<()>,
    abort_tx: Arc<watch::Sender<bool>>,
}

impl JobHandle {
    /// Confirms the prompt the device is waiting on.
    pub fn confirm(&self) {
        // The job may already have finished; nothing to confirm then.
        let _ = self.confirm_tx.send(());
    }

    /// Asks the device to stop as soon as it safely can.
    pub fn abort(&self) {
        self.abort_tx.send_replace(true);
    }
}

/// The device's side of a running job.
#[derive(Debug)]
pub struct JobControl {
    confirm_rx: mpsc::UnboundedReceiver<()>,
    abort_rx: watch::Receiver<bool>,
}

impl JobControl {
    /// Whether the job has been aborted (or its handle dropped).
    pub fn is_aborted(&self) -> bool {
        *self.abort_rx.borrow() || self.abort_rx.has_changed().is_err()
    }

    /// Returns [`DeviceError::Aborted`] if the job has been aborted.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Aborted`] when aborted.
    pub fn check(&self) -> Result<()> {
        if self.is_aborted() {
            Err(DeviceError::Aborted)
        } else {
            Ok(())
        }
    }

    /// Discards confirmations sent before the current prompt. Call this just
    /// before publishing a prompt, so an early click cannot answer it.
    pub fn clear_pending(&mut self) {
        while self.confirm_rx.try_recv().is_ok() {}
    }

    /// Takes a pending confirmation without waiting, for devices that poll
    /// the machine while a prompt is shown (the user may answer on the
    /// machine or in the app).
    pub fn take_confirmation(&mut self) -> bool {
        self.confirm_rx.try_recv().is_ok()
    }

    /// Waits for the user to confirm the current prompt.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Aborted`] if the job is aborted first.
    pub async fn confirmed(&mut self) -> Result<()> {
        self.check()?;
        let abort = &mut self.abort_rx;
        tokio::select! {
            biased;
            _ = abort.wait_for(|aborted| *aborted) => Err(DeviceError::Aborted),
            msg = self.confirm_rx.recv() => msg.ok_or(DeviceError::Aborted),
        }
    }

    /// Sleeps for `duration`, waking early if the job is aborted.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Aborted`] if the job is aborted first.
    pub async fn sleep(&mut self, duration: Duration) -> Result<()> {
        self.check()?;
        let abort = &mut self.abort_rx;
        tokio::select! {
            biased;
            _ = abort.wait_for(|aborted| *aborted) => Err(DeviceError::Aborted),
            () = tokio::time::sleep(duration) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn confirm_wakes_waiter() {
        let (handle, mut control) = job_control();
        handle.confirm();
        assert_eq!(control.confirmed().await, Ok(()));
    }

    #[tokio::test]
    async fn clear_pending_drops_early_confirms() {
        let (handle, mut control) = job_control();
        handle.confirm();
        control.clear_pending();
        let waiter = tokio::spawn(async move { control.confirmed().await });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        handle.confirm();
        assert_eq!(waiter.await.unwrap(), Ok(()));
    }

    #[tokio::test]
    async fn take_confirmation_does_not_wait() {
        let (handle, mut control) = job_control();
        assert!(!control.take_confirmation());
        handle.confirm();
        assert!(control.take_confirmation());
        assert!(!control.take_confirmation());
    }

    #[tokio::test]
    async fn abort_wakes_waiter() {
        let (handle, mut control) = job_control();
        let waiter = tokio::spawn(async move { control.confirmed().await });
        handle.abort();
        assert_eq!(waiter.await.unwrap(), Err(DeviceError::Aborted));
    }

    #[tokio::test(start_paused = true)]
    async fn abort_interrupts_sleep() {
        let (handle, mut control) = job_control();
        let sleeper = tokio::spawn(async move { control.sleep(Duration::from_secs(3600)).await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        handle.abort();
        assert_eq!(sleeper.await.unwrap(), Err(DeviceError::Aborted));
    }

    #[tokio::test(start_paused = true)]
    async fn sleep_completes_when_not_aborted() {
        let (_handle, mut control) = job_control();
        assert_eq!(control.sleep(Duration::from_secs(5)).await, Ok(()));
    }

    #[tokio::test]
    async fn dropping_handle_aborts() {
        let (handle, mut control) = job_control();
        drop(handle);
        assert!(control.is_aborted());
        assert_eq!(control.confirmed().await, Err(DeviceError::Aborted));
        assert_eq!(
            control.sleep(Duration::from_secs(1)).await,
            Err(DeviceError::Aborted)
        );
    }
}
