//! Print alignment marks: an L-shaped line printed in each corner of the
//! paper, which the machine's sensor finds before cutting.
//!
//! In units of the mark width `w`, the top-left mark is a white tile
//! 1.5 w square with its inner 0.5 w square cut away, so it reaches 1.5 w
//! along each paper edge and w on the diagonal. On it a black L of line
//! thickness `t`: one bar along x and one along y, both centered 0.5 w from
//! the paper edges and running out to the tile's edge. Its reference point is
//! where the two bars' center lines meet, (0.5 w, 0.5 w). The other corners
//! mirror it, so every L opens toward the paper's middle.
//!
//! The top-left L alone has a gap at its corner holding a small triangle
//! pointing at the top edge, so the sheet's orientation can be told at a
//! glance.
//!
//! Each mark is scanned four times, crossing each bar from both sides at w
//! from the paper edges: x scans run 0.5 w from 0.25 w to 0.75 w and back, y
//! scans the same along y. The mean of a pair is taken as the bar's
//! position, which cancels any bias that depends on the scan direction. (A
//! scan was expected to stop at the bar's near edge, but a real machine
//! reported nearly the same point from both sides.)
//!
//! Every black shape is a separate polygon with no overlaps, so a print that
//! fills them with the even-odd rule draws them solid.

use latticecut_device::{Alignment, AlignmentMark, Point, ScanLine, Size};

/// Tile size, in mark widths.
const TILE: f64 = 1.5;
/// Center line of the L's bars, in mark widths from the paper edges.
const LINE: f64 = 0.5;
/// Where the scans cross the bars, in mark widths from the paper edges.
const SCAN_AT: f64 = 1.0;
/// Where scans start and stop, in mark widths, either side of the bar.
const SCAN_NEAR: f64 = 0.25;
const SCAN_FAR: f64 = 0.75;
/// Top-left orientation triangle, in line thicknesses: the bars start this
/// far past the corner point, and the triangle is this wide and reaches this
/// far either side of the corner point.
const GAP: f64 = 1.4;
const TRIANGLE_WIDTH: f64 = 1.5;
const TRIANGLE_REACH: f64 = 0.6;

/// The corners, in scan order: name and whether x and y are mirrored.
const CORNERS: [(&str, bool, bool); 4] = [
    ("Top left", false, false),
    ("Top right", true, false),
    ("Bottom right", true, true),
    ("Bottom left", false, true),
];

/// Mark size: width and line thickness, inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkSize {
    /// Mark width `w`.
    pub width: f64,
    /// Line thickness `t`.
    pub thickness: f64,
}

/// The marks as shapes to print, in paper (= mat) inches: closed polygons,
/// white tiles first, then the black lines on top.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarkShapes {
    /// White tiles, one per corner.
    pub white: Vec<Vec<Point>>,
    /// Black shapes, none overlapping: an L per corner, or for the top left
    /// two bars and a triangle.
    pub black: Vec<Vec<Point>>,
}

/// Why marks can't be used on this paper.
pub fn check(paper: Size, size: MarkSize) -> Result<(), String> {
    let MarkSize {
        width: w,
        thickness: t,
    } = size;
    if !(w > 0.0 && t > 0.0) {
        return Err("alignment mark width and line thickness must be positive".into());
    }
    // The scans start a quarter width either side of the line's center, and
    // the top-left gap must leave the bars long enough to scan.
    if t >= w / 4.0 {
        return Err(format!(
            "alignment line must be thinner than a quarter of the mark width ({} in)",
            w / 4.0
        ));
    }
    if 2.0 * TILE * w > paper.width.min(paper.height) {
        return Err(format!(
            "alignment marks {w} in wide don't fit on {} x {} in paper",
            paper.width, paper.height
        ));
    }
    Ok(())
}

fn corner(paper: Size, flip_x: bool, flip_y: bool) -> impl Fn(f64, f64) -> Point {
    move |x, y| {
        Point::new(
            if flip_x { paper.width - x } else { x },
            if flip_y { paper.height - y } else { y },
        )
    }
}

fn polygon(at: &impl Fn(f64, f64) -> Point, points: &[(f64, f64)]) -> Vec<Point> {
    let mut out: Vec<Point> = points.iter().map(|&(x, y)| at(x, y)).collect();
    out.push(out[0]);
    out
}

/// The four marks' shapes.
pub fn shapes(paper: Size, size: MarkSize) -> MarkShapes {
    let MarkSize {
        width: w,
        thickness: t,
    } = size;
    let (tile, notch, c, h) = (TILE * w, SCAN_AT * w, LINE * w, t / 2.0);
    let mut out = MarkShapes::default();
    for (i, (_, fx, fy)) in CORNERS.into_iter().enumerate() {
        let at = corner(paper, fx, fy);
        out.white.push(polygon(
            &at,
            &[
                (0.0, 0.0),
                (tile, 0.0),
                (tile, notch),
                (notch, notch),
                (notch, tile),
                (0.0, tile),
            ],
        ));
        if i == 0 {
            // Bars stopping short of the corner, and a triangle pointing at
            // the top edge in the gap.
            let start = c + GAP * t;
            let (half, reach) = (TRIANGLE_WIDTH * t / 2.0, TRIANGLE_REACH * t);
            out.black.push(polygon(
                &at,
                &[(start, c - h), (tile, c - h), (tile, c + h), (start, c + h)],
            ));
            out.black.push(polygon(
                &at,
                &[(c - h, start), (c + h, start), (c + h, tile), (c - h, tile)],
            ));
            out.black.push(polygon(
                &at,
                &[(c, c - reach), (c + half, c + reach), (c - half, c + reach)],
            ));
        } else {
            out.black.push(polygon(
                &at,
                &[
                    (c - h, c - h),
                    (tile, c - h),
                    (tile, c + h),
                    (c + h, c + h),
                    (c + h, tile),
                    (c - h, tile),
                ],
            ));
        }
    }
    out
}

/// The scans that find the four marks, for [`latticecut_device::CutJob::alignment`].
pub fn alignment(paper: Size, size: MarkSize) -> Alignment {
    let w = size.width;
    let marks = CORNERS
        .iter()
        .map(|&(name, fx, fy)| {
            let at = corner(paper, fx, fy);
            let (near, far, across) = (SCAN_NEAR * w, SCAN_FAR * w, SCAN_AT * w);
            let line = |a: Point, b: Point| ScanLine { start: a, end: b };
            AlignmentMark {
                name: name.into(),
                expected: at(LINE * w, LINE * w),
                // Toward the bar from outside the L, then from inside it.
                x_scans: vec![
                    line(at(near, across), at(far, across)),
                    line(at(far, across), at(near, across)),
                ],
                y_scans: vec![
                    line(at(across, near), at(across, far)),
                    line(at(across, far), at(across, near)),
                ],
            }
        })
        .collect();
    Alignment {
        marks,
        offset: Point::new(0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTER: Size = Size::new(8.5, 11.0);
    const DEFAULT: MarkSize = MarkSize {
        width: 1.0,
        thickness: 0.0625,
    };

    #[test]
    fn top_left_matches_the_drawing() {
        let a = alignment(LETTER, DEFAULT);
        let tl = &a.marks[0];
        assert_eq!(tl.name, "Top left");
        // X scan starts at (0.25, 1) and moves 0.5.
        assert_eq!(tl.x_scans[0].start, Point::new(0.25, 1.0));
        assert_eq!(tl.x_scans[0].end, Point::new(0.75, 1.0));
        assert_eq!(tl.x_scans[1].start, Point::new(0.75, 1.0));
        assert_eq!(tl.y_scans[0].start, Point::new(1.0, 0.25));
        assert_eq!(tl.y_scans[1].end, Point::new(1.0, 0.25));
        // The lines are centered on the width's midpoint.
        assert_eq!(tl.expected, Point::new(0.5, 0.5));
        let s = shapes(LETTER, DEFAULT);
        let along_x = &s.black[0];
        assert!(along_x.contains(&Point::new(1.5, 0.46875)));
        assert!(along_x.contains(&Point::new(1.5, 0.53125)));
        // A gap at the corner, holding a triangle pointing up.
        assert!(along_x.iter().all(|p| p.x > 0.55));
        let triangle = &s.black[2];
        assert_eq!(triangle.len(), 4);
        assert!(triangle.contains(&Point::new(0.5, 0.5 - 0.6 * 0.0625)));
    }

    #[test]
    fn other_corners_mirror_against_the_paper_edges() {
        let a = alignment(LETTER, DEFAULT);
        let br = &a.marks[2];
        assert_eq!(br.name, "Bottom right");
        assert_eq!(br.expected, Point::new(8.0, 10.5));
        assert_eq!(br.x_scans[0].start, Point::new(8.25, 10.0));
        assert_eq!(br.x_scans[0].end, Point::new(7.75, 10.0));
        let s = shapes(LETTER, DEFAULT);
        assert_eq!(s.white.len(), 4);
        // Top left: two bars and a triangle; the others one L each.
        assert_eq!(s.black.len(), 6);
        // The top-right tile reaches the right edge; its L is one polygon
        // with its outer corner where the bars' outer edges meet.
        assert!(s.white[1].iter().any(|p| p.x == 8.5 && p.y == 0.0));
        assert!(s.black[3].contains(&Point::new(8.5 - 0.46875, 0.46875)));
    }

    #[test]
    fn marks_must_fit() {
        assert!(check(LETTER, DEFAULT).is_ok());
        assert!(check(Size::new(2.5, 11.0), DEFAULT).is_err());
        let size = |thickness| MarkSize {
            width: 1.0,
            thickness,
        };
        assert!(check(LETTER, size(0.0)).is_err());
        assert!(check(LETTER, size(0.25)).is_err());
        assert!(check(LETTER, size(0.2)).is_ok());
    }
}
