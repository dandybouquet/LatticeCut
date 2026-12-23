use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Capabilities, DeviceError, Result};

/// Tolerance for geometry comparisons, in inches.
const EPSILON: f64 = 1e-6;

/// A point in inches. The origin is the mat's top-left corner, x points right
/// and y points down.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Point {
    /// Distance from the left edge of the mat.
    pub x: f64,
    /// Distance from the top edge of the mat.
    pub y: f64,
}

impl Point {
    /// Creates a point.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Straight-line distance to `other`.
    pub fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A width and height in inches.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Size {
    /// Horizontal extent.
    pub width: f64,
    /// Vertical extent.
    pub height: f64,
}

impl Size {
    /// Creates a size.
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }

    /// Whether two sizes match within [`EPSILON`].
    pub fn approx_eq(self, other: Size) -> bool {
        (self.width - other.width).abs() < EPSILON && (self.height - other.height).abs() < EPSILON
    }
}

/// An axis-aligned rectangle in inches.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Horizontal extent.
    pub width: f64,
    /// Vertical extent.
    pub height: f64,
}

impl Rect {
    /// Creates a rectangle.
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Whether `p` lies inside or on the edge of the rectangle.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x - EPSILON
            && p.y >= self.y - EPSILON
            && p.x <= self.x + self.width + EPSILON
            && p.y <= self.y + self.height + EPSILON
    }
}

/// The kind of tool a pass needs. Drivers map these onto their own slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// A cutting blade.
    Blade,
    /// A scoring tool (stylus or wheel).
    Scorer,
    /// A pen, for drawing.
    Pen,
}

/// The material being cut, resolved from the app's material presets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Material {
    /// Preset key in the material library (e.g. `light_cardstock`), which a
    /// driver can use to look up its own calibration for the material.
    #[serde(default)]
    pub key: String,
    /// Preset name, for display.
    pub name: String,
    /// Default force in grams-force; passes may override it.
    pub force: f64,
}

/// One tool's worth of work: a set of polylines run with the same tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pass {
    /// Tool needed for this pass.
    pub tool: ToolKind,
    /// Force override in grams-force; the material's force when `None`.
    #[serde(default)]
    pub force: Option<f64>,
    /// Polylines in run order. Each has at least two points.
    pub paths: Vec<Vec<Point>>,
}

impl Pass {
    /// Total tool-down length of the pass, in inches.
    pub fn length(&self) -> f64 {
        self.paths.iter().map(|p| polyline_length(p)).sum()
    }
}

/// One straight sensor scan: the head moves from `start` toward `end` and
/// stops at the first printed edge it sees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ScanLine {
    /// Where the scan starts, mat inches.
    pub start: Point,
    /// Where it stops if it sees no edge.
    pub end: Point,
}

/// One printed alignment mark: where its reference point should be and the
/// scans that find it. The `x_scans` cross a line parallel to y, from either
/// side, so the mean of the edges they find is that line's center x; the
/// `y_scans` likewise give y.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AlignmentMark {
    /// Display name, e.g. "Top left".
    pub name: String,
    /// Where the mark's reference point is printed, mat inches.
    pub expected: Point,
    /// Scans along x.
    pub x_scans: Vec<ScanLine>,
    /// Scans along y.
    pub y_scans: Vec<ScanLine>,
}

/// Print alignment: printed marks the device finds with its sensor before
/// cutting, to see how far the print is from where the job expects it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Alignment {
    /// Marks, scanned in order.
    pub marks: Vec<AlignmentMark>,
    /// Added to the correction found from the marks, inches: the user's
    /// calibration of where this machine's blade cuts relative to where its
    /// sensor sees.
    #[serde(default)]
    pub offset: Point,
}

/// Where one mark was found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MarkResult {
    /// The mark's name.
    pub name: String,
    /// Where it should be.
    pub expected: Point,
    /// Where it was found: the mean of the x scans' edges and of the y
    /// scans' edges.
    pub found: Point,
}

impl MarkResult {
    /// Found minus expected.
    pub fn error(&self) -> Point {
        Point::new(
            self.found.x - self.expected.x,
            self.found.y - self.expected.y,
        )
    }
}

/// The outcome of print alignment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AlignmentResult {
    /// Each mark, in scan order.
    pub marks: Vec<MarkResult>,
    /// Mean error over the marks (found minus expected), inches.
    pub error: Point,
    /// What was applied to the cut paths: the fitted correction, plus any
    /// machine calibration offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub applied: Option<Correction>,
}

/// A 2D affine map `(x, y) → (a x + b y + c, d x + e y + f)`, stored as
/// `[a, b, c, d, e, f]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Correction(pub [f64; 6]);

impl Correction {
    /// Leaves points where they are.
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    /// A shift by `by`.
    pub fn translation(by: Point) -> Self {
        Self([1.0, 0.0, by.x, 0.0, 1.0, by.y])
    }

    /// Maps `p`.
    pub fn apply(&self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point::new(a * p.x + b * p.y + c, d * p.x + e * p.y + f)
    }

    /// This map followed by a shift.
    pub fn then_shift(self, by: Point) -> Self {
        let [a, b, c, d, e, f] = self.0;
        Self([a, b, c + by.x, d, e, f + by.y])
    }

    /// The least-squares affine map taking each `from` point to its `to`
    /// point. With fewer than three points, or points in a line, only the
    /// mean shift.
    pub fn fit(pairs: &[(Point, Point)]) -> Self {
        let n = pairs.len() as f64;
        let mean_shift = || {
            let (sx, sy) = pairs
                .iter()
                .fold((0.0, 0.0), |(x, y), (a, b)| (x + b.x - a.x, y + b.y - a.y));
            Self::translation(Point::new(sx / n.max(1.0), sy / n.max(1.0)))
        };
        if pairs.len() < 3 {
            return mean_shift();
        }
        // Normal equations: [Σxx Σxy Σx; Σxy Σyy Σy; Σx Σy n] · (a, b, c) = (Σx x', Σy x', Σx').
        let mut m = [[0.0; 3]; 3];
        let (mut rx, mut ry) = ([0.0; 3], [0.0; 3]);
        for (p, q) in pairs {
            let v = [p.x, p.y, 1.0];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += v[i] * v[j];
                }
                rx[i] += v[i] * q.x;
                ry[i] += v[i] * q.y;
            }
        }
        match (solve3(m, rx), solve3(m, ry)) {
            (Some([a, b, c]), Some([d, e, f])) => Self([a, b, c, d, e, f]),
            _ => mean_shift(),
        }
    }
}

/// Solves `m · x = r` by Cramer's rule; `None` if `m` is (nearly) singular.
fn solve3(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(m);
    if d.abs() < 1e-12 {
        return None;
    }
    let mut out = [0.0; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut mk = m;
        for (row, v) in mk.iter_mut().zip(r) {
            row[k] = v;
        }
        *o = det(mk) / d;
    }
    Some(out)
}

impl AlignmentResult {
    /// The map from where the job expects the print to where it was found:
    /// applied to the cut paths, it moves them onto the print.
    pub fn correction(&self) -> Correction {
        let pairs: Vec<_> = self.marks.iter().map(|m| (m.expected, m.found)).collect();
        Correction::fit(&pairs)
    }

    /// Collects mark results and their mean error.
    pub fn new(marks: Vec<MarkResult>) -> Self {
        let n = marks.len().max(1) as f64;
        let (sx, sy) = marks.iter().fold((0.0, 0.0), |(x, y), m| {
            let e = m.error();
            (x + e.x, y + e.y)
        });
        Self {
            marks,
            error: Point::new(sx / n, sy / n),
            applied: None,
        }
    }
}

/// The mean of the edges a mark's scans found along one axis.
///
/// # Errors
///
/// [`DeviceError::Device`] if no scan saw an edge.
pub fn mean_edge(mark: &str, axis: &str, edges: &[Option<f64>]) -> Result<f64> {
    let found: Vec<f64> = edges.iter().flatten().copied().collect();
    if found.len() < edges.len() || found.is_empty() {
        return Err(DeviceError::Device(format!(
            "print alignment: the {mark} mark was not found along {axis} ({} of {} scans saw an edge); check the print and the sheet",
            found.len(),
            edges.len()
        )));
    }
    Ok(found.iter().sum::<f64>() / found.len() as f64)
}

/// A device-independent job for one mat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CutJob {
    /// Display name, e.g. the mat name.
    pub name: String,
    /// Material on the mat.
    pub material: Material,
    /// Size of the mat.
    pub mat_size: Size,
    /// Area of the mat covered by material; all paths lie inside it.
    pub paper_area: Rect,
    /// Passes, run in order.
    pub passes: Vec<Pass>,
    /// Print alignment to run before the passes, if the print has marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alignment: Option<Alignment>,
}

impl CutJob {
    /// The job with every path moved by `correction`, e.g. onto where print
    /// alignment found the print. Points are kept on the material.
    pub fn corrected(&self, correction: Correction) -> CutJob {
        let mat = Rect::new(0.0, 0.0, self.mat_size.width, self.mat_size.height);
        let area = self.paper_area;
        let (x0, y0) = (area.x.max(mat.x), area.y.max(mat.y));
        let (x1, y1) = (
            (area.x + area.width).min(mat.width),
            (area.y + area.height).min(mat.height),
        );
        let keep = |p: Point| Point::new(p.x.clamp(x0, x1), p.y.clamp(y0, y1));
        let mut job = self.clone();
        for pass in &mut job.passes {
            for path in &mut pass.paths {
                for p in path.iter_mut() {
                    *p = keep(correction.apply(*p));
                }
            }
        }
        job
    }

    /// Total tool-down length of all passes, in inches.
    pub fn length(&self) -> f64 {
        self.passes.iter().map(Pass::length).sum()
    }

    /// Force to use for `pass`, in grams-force.
    pub fn force_for(&self, pass: &Pass) -> f64 {
        pass.force.unwrap_or(self.material.force)
    }

    /// Checks the job is well formed and fits the device.
    ///
    /// # Errors
    ///
    /// [`DeviceError::InvalidJob`] if the job has no paths, a path has fewer
    /// than two points, a point lies outside the mat or paper area, or a force
    /// is out of range; [`DeviceError::Unsupported`] if the device lacks a
    /// tool or mat size the job needs.
    pub fn validate(&self, caps: &Capabilities) -> Result<()> {
        let invalid = |msg: String| Err(DeviceError::InvalidJob(msg));
        if self.passes.iter().all(|p| p.paths.is_empty()) {
            return invalid("job has no paths".into());
        }
        if !caps.mat_sizes.is_empty() && !caps.mat_sizes.iter().any(|s| s.approx_eq(self.mat_size))
        {
            return Err(DeviceError::Unsupported(format!(
                "{} x {} in mat",
                self.mat_size.width, self.mat_size.height
            )));
        }
        let mat = Rect::new(0.0, 0.0, self.mat_size.width, self.mat_size.height);
        if let Some(alignment) = &self.alignment {
            if !caps.scans {
                return Err(DeviceError::Unsupported(
                    "print alignment (this machine has no scanner)".into(),
                ));
            }
            for mark in &alignment.marks {
                let lines = mark.x_scans.iter().chain(&mark.y_scans);
                if mark.x_scans.is_empty() || mark.y_scans.is_empty() {
                    return invalid(format!("alignment mark {} has no scans", mark.name));
                }
                if lines
                    .flat_map(|l| [l.start, l.end])
                    .any(|p| !mat.contains(p))
                {
                    return invalid(format!(
                        "alignment mark {} is scanned off the mat",
                        mark.name
                    ));
                }
            }
        }
        for (i, pass) in self.passes.iter().enumerate() {
            if !caps.supports(pass.tool) {
                return Err(DeviceError::Unsupported(format!("{:?} tool", pass.tool)));
            }
            let force = self.force_for(pass);
            if let Some((lo, hi)) = caps.force_range {
                if force < lo || force > hi {
                    return invalid(format!("pass {i}: force {force} outside {lo}..={hi}"));
                }
            }
            for path in &pass.paths {
                if path.len() < 2 {
                    return invalid(format!("pass {i}: path has < 2 points"));
                }
                if let Some(p) = path
                    .iter()
                    .find(|p| !mat.contains(**p) || !self.paper_area.contains(**p))
                {
                    return invalid(format!(
                        "pass {i}: point ({}, {}) is outside the material",
                        p.x, p.y
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Length of a polyline, in inches.
pub(crate) fn polyline_length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolSlot;

    fn caps() -> Capabilities {
        Capabilities {
            mat_sizes: vec![Size::new(12.0, 12.0)],
            tool_slots: vec![ToolSlot {
                name: "A".into(),
                kinds: vec![ToolKind::Blade],
            }],
            force_range: Some((10.0, 500.0)),
            loads_material: true,
            has_start_button: true,
            reports_position: false,
            reports_progress: false,
            scans: false,
        }
    }

    fn square(x: f64, y: f64, s: f64) -> Vec<Point> {
        vec![
            Point::new(x, y),
            Point::new(x + s, y),
            Point::new(x + s, y + s),
            Point::new(x, y + s),
            Point::new(x, y),
        ]
    }

    fn job(paths: Vec<Vec<Point>>) -> CutJob {
        CutJob {
            alignment: None,
            name: "test".into(),
            material: Material {
                key: "cardstock".into(),
                name: "Cardstock".into(),
                force: 150.0,
            },
            mat_size: Size::new(12.0, 12.0),
            paper_area: Rect::new(0.0, 0.0, 12.0, 12.0),
            passes: vec![Pass {
                tool: ToolKind::Blade,
                force: None,
                paths,
            }],
        }
    }

    #[test]
    fn length_sums_paths() {
        let j = job(vec![square(1.0, 1.0, 1.0), square(3.0, 3.0, 2.0)]);
        assert!((j.length() - 12.0).abs() < 1e-9);
    }

    #[test]
    fn valid_job_passes() {
        assert_eq!(job(vec![square(1.0, 1.0, 1.0)]).validate(&caps()), Ok(()));
    }

    #[test]
    fn rejects_empty_job() {
        let err = job(vec![]).validate(&caps()).unwrap_err();
        assert!(matches!(err, DeviceError::InvalidJob(_)));
    }

    #[test]
    fn rejects_point_off_mat() {
        let err = job(vec![square(11.5, 1.0, 1.0)])
            .validate(&caps())
            .unwrap_err();
        assert!(matches!(err, DeviceError::InvalidJob(_)));
    }

    #[test]
    fn rejects_point_off_paper() {
        let mut j = job(vec![square(9.0, 1.0, 2.0)]);
        j.paper_area = Rect::new(0.0, 0.0, 8.5, 11.0);
        assert!(matches!(
            j.validate(&caps()),
            Err(DeviceError::InvalidJob(_))
        ));
    }

    #[test]
    fn rejects_unsupported_tool_and_mat() {
        let mut j = job(vec![square(1.0, 1.0, 1.0)]);
        j.passes[0].tool = ToolKind::Pen;
        assert!(matches!(
            j.validate(&caps()),
            Err(DeviceError::Unsupported(_))
        ));

        let mut j = job(vec![square(1.0, 1.0, 1.0)]);
        j.mat_size = Size::new(12.0, 24.0);
        assert!(matches!(
            j.validate(&caps()),
            Err(DeviceError::Unsupported(_))
        ));
    }

    #[test]
    fn rejects_force_out_of_range() {
        let mut j = job(vec![square(1.0, 1.0, 1.0)]);
        j.passes[0].force = Some(900.0);
        assert!(matches!(
            j.validate(&caps()),
            Err(DeviceError::InvalidJob(_))
        ));
    }

    #[test]
    fn material_round_trips() {
        // Materials sent before keys still read.
        let m: Material = serde_json::from_str(r#"{"name":"Cardstock","force":150}"#).unwrap();
        assert_eq!(m.key, "");
        let json = r#"{"key":"cardstock","name":"Cardstock","force":150}"#;
        let m: Material = serde_json::from_str(json).unwrap();
        assert_eq!(m.key, "cardstock");
        let back = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<Material>(&back).unwrap(), m);
    }

    #[test]
    fn alignment_needs_a_scanner_and_scans_on_the_mat() {
        let mark = |end: Point| AlignmentMark {
            name: "Top left".into(),
            expected: Point::new(0.5, 0.5),
            x_scans: vec![ScanLine {
                start: Point::new(0.25, 1.0),
                end,
            }],
            y_scans: vec![ScanLine {
                start: Point::new(1.0, 0.25),
                end: Point::new(1.0, 0.75),
            }],
        };
        let mut j = job(vec![square(1.0, 1.0, 1.0)]);
        j.alignment = Some(Alignment {
            marks: vec![mark(Point::new(0.75, 1.0))],
            offset: Point::new(0.0, 0.0),
        });
        assert!(matches!(
            j.validate(&caps()),
            Err(DeviceError::Unsupported(_))
        ));
        let scanner = Capabilities {
            scans: true,
            ..caps()
        };
        assert_eq!(j.validate(&scanner), Ok(()));
        j.alignment = Some(Alignment {
            marks: vec![mark(Point::new(-0.5, 1.0))],
            offset: Point::new(0.0, 0.0),
        });
        assert!(matches!(
            j.validate(&scanner),
            Err(DeviceError::InvalidJob(_))
        ));
    }

    #[test]
    fn correction_fits_shift_rotation_and_scale() {
        let close = |a: Point, b: Point| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9;
        let corners =
            [(0.5, 0.5), (8.0, 0.5), (8.0, 10.5), (0.5, 10.5)].map(|(x, y)| Point::new(x, y));
        // A print shifted, slightly rotated and scaled.
        let truth = Correction([1.001, -0.002, 0.03, 0.002, 1.001, -0.02]);
        let pairs: Vec<_> = corners.iter().map(|&p| (p, truth.apply(p))).collect();
        let fit = Correction::fit(&pairs);
        let probe = Point::new(4.0, 6.0);
        assert!(close(fit.apply(probe), truth.apply(probe)), "{fit:?}");
        // One mark: just its shift.
        let one = Correction::fit(&pairs[..1]);
        assert!(close(
            one.apply(probe),
            Point::new(4.0 + (pairs[0].1.x - 0.5), 6.0 + (pairs[0].1.y - 0.5))
        ));
        assert_eq!(
            Correction::IDENTITY
                .then_shift(Point::new(1.0, 2.0))
                .apply(probe),
            Point::new(5.0, 8.0)
        );
    }

    #[test]
    fn corrected_jobs_move_every_path_and_stay_on_the_paper() {
        let j = job(vec![
            square(1.0, 1.0, 1.0),
            vec![Point::new(0.0, 0.0), Point::new(1.0, 0.0)],
        ]);
        let moved = j.corrected(Correction::translation(Point::new(0.5, -0.25)));
        assert_eq!(moved.passes[0].paths[0][0], Point::new(1.5, 0.75));
        // Pushed off the paper: clamped back onto it.
        assert_eq!(moved.passes[0].paths[1][0], Point::new(0.5, 0.0));
        assert_eq!(moved.validate(&caps()), Ok(()));
    }

    #[test]
    fn alignment_result_averages_the_errors() {
        let r = AlignmentResult::new(vec![
            MarkResult {
                name: "a".into(),
                expected: Point::new(1.0, 1.0),
                found: Point::new(1.1, 0.9),
            },
            MarkResult {
                name: "b".into(),
                expected: Point::new(5.0, 5.0),
                found: Point::new(5.3, 5.1),
            },
        ]);
        assert!((r.error.x - 0.2).abs() < 1e-9 && r.error.y.abs() < 1e-9);
        assert_eq!(mean_edge("a", "x", &[Some(1.0), Some(2.0)]), Ok(1.5));
        assert!(mean_edge("a", "x", &[Some(1.0), None]).is_err());
    }
}
