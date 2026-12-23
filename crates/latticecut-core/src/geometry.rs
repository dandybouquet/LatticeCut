//! Transforms between a node's local coordinates and its parent's.

use kurbo::Affine;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A node's placement relative to its parent: scale, then rotate, then
/// translate. A flip is a negative scale.
///
/// With the y axis pointing down, a positive rotation turns clockwise on
/// screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct Transform {
    /// Horizontal offset, inches.
    pub x: f64,
    /// Vertical offset, inches.
    pub y: f64,
    /// Rotation, degrees.
    pub rotation: f64,
    /// Horizontal scale factor.
    pub scale_x: f64,
    /// Vertical scale factor.
    pub scale_y: f64,
}

impl Transform {
    /// No change.
    pub const IDENTITY: Transform = Transform {
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
    };

    /// A pure translation.
    pub const fn translate(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            ..Self::IDENTITY
        }
    }

    /// The transform as an affine matrix mapping local to parent coordinates.
    pub fn affine(&self) -> Affine {
        Affine::translate((self.x, self.y))
            * Affine::rotate(self.rotation.to_radians())
            * Affine::scale_non_uniform(self.scale_x, self.scale_y)
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Point;

    fn close(a: Point, b: Point) -> bool {
        (a - b).hypot() < 1e-9
    }

    #[test]
    fn applies_scale_then_rotate_then_translate() {
        let t = Transform {
            x: 10.0,
            y: 5.0,
            rotation: 90.0,
            scale_x: 2.0,
            scale_y: 1.0,
        };
        // (1, 0) -> scale (2, 0) -> rotate 90° (0, 2) -> translate (10, 7).
        assert!(close(
            t.affine() * Point::new(1.0, 0.0),
            Point::new(10.0, 7.0)
        ));
    }

    #[test]
    fn missing_fields_default_to_identity() {
        let t: Transform = serde_json::from_str(r#"{"x": 3}"#).unwrap();
        assert_eq!(t, Transform::translate(3.0, 0.0));
    }
}
