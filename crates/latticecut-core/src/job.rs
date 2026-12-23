//! Building a device-independent [`CutJob`] for one mat.
//!
//! The pieces on the mat (every copy of every unit) are flattened to
//! polylines in mat coordinates and grouped into passes:
//!
//! 1. scores, with the score tool from the cut settings;
//! 2. cuts, with the cut tool.
//!
//! Guides are never sent. Within a pass, paths are ordered to keep travel
//! short: a greedy nearest-neighbour tour from the mat origin, where each path
//! may start at whichever point is closest (any vertex of a closed path, either
//! end of an open one). For cuts, a path is only cut after every path inside
//! it, so holes and inner details are cut while the material around them is
//! still held.
//!
//! Anything outside the usable area (the paper inset by the margin) is
//! clipped off: the machine only cuts the parts of paths inside it.

use kurbo::{BezPath, PathEl};
use latticecut_device::{CutJob, Pass, Point, Rect, Size, ToolKind};
use thiserror::Error;

use crate::alignment::{self, MarkSize};
use crate::project::{Action, Project};
use crate::settings::{CutSettings, MaterialLibrary};

/// Maximum distance between a curve and its flattened polyline, inches.
/// Fine enough that a curve turns by only a few degrees per point (about
/// 6°, as in common cutting software): with 0.002 in the knife path turned
/// 13° per point and the cutter shook on curves.
pub const FLATTEN_TOLERANCE: f64 = 0.0002;

/// Distance under which two points are the same, inches.
const SAME_POINT: f64 = 1e-6;

/// Errors building a job.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum JobError {
    /// No layout with this id.
    #[error("no layout with id {0:?}")]
    UnknownLayout(String),
    /// No mat with this id in the layout.
    #[error("no mat with id {0:?}")]
    UnknownMat(String),
    /// The resolved material isn't in the preset library.
    #[error("material {0:?} is not in the material presets")]
    UnknownMaterial(String),
    /// Nothing on the mat to cut or score.
    #[error("nothing to cut on this mat")]
    Empty,
    /// Alignment marks are on but can't be used.
    #[error("print alignment: {0}")]
    Alignment(String),
}

/// Builds the job for one mat of a layout.
///
/// # Errors
///
/// [`JobError`] if the layout, mat or material can't be found, or the mat has
/// nothing to cut or score.
pub fn build_job(
    project: &Project,
    layout_id: &str,
    mat_id: &str,
    app: &CutSettings,
    materials: &MaterialLibrary,
) -> Result<CutJob, JobError> {
    let layout = project
        .layout(layout_id)
        .ok_or_else(|| JobError::UnknownLayout(layout_id.into()))?;
    let mat = layout
        .mat(mat_id)
        .ok_or_else(|| JobError::UnknownMat(mat_id.into()))?;
    let settings = project.cut_settings_for(app, layout, mat);
    let (material_key, material) = materials
        .get(&settings.material)
        .ok_or_else(|| JobError::UnknownMaterial(settings.material.clone()))?;

    let mut draws = Vec::new();
    let mut scores = Vec::new();
    let mut cuts = Vec::new();
    for (piece, affine) in project.mat_pieces(layout, mat_id, settings.paper_size) {
        let target = match piece.action {
            Action::Cut => &mut cuts,
            Action::Score => &mut scores,
            Action::Draw => &mut draws,
            Action::Guide
            | Action::Print
            | Action::PrintFront
            | Action::PrintBack
            | Action::None
            | Action::Palette => continue,
        };
        let Ok(mut path) = BezPath::from_svg(&piece.path) else {
            continue;
        };
        path.apply_affine(affine);
        target.extend(flatten_path(&path, FLATTEN_TOLERANCE));
    }
    let usable = settings.usable_area();
    let [draws, scores, cuts] = [draws, scores, cuts].map(|paths| clip_paths(paths, usable));
    if draws.is_empty() && scores.is_empty() && cuts.is_empty() {
        return Err(JobError::Empty);
    }

    let mut head = Point::new(0.0, 0.0);
    let mut passes = Vec::new();
    // Draw and score before cutting, while the material is still whole.
    for (tool, paths, inside_first) in [
        (ToolKind::Pen, draws, false),
        (settings.score_tool, scores, false),
        (settings.cut_tool, cuts, true),
    ] {
        if paths.is_empty() {
            continue;
        }
        let ordered = order_paths(paths, head, inside_first);
        head = *ordered.last().and_then(|p| p.last()).unwrap_or(&head);
        passes.push(Pass {
            tool,
            force: None,
            paths: ordered,
        });
    }

    let size = settings.mat_size;
    let alignment = if settings.scan_alignment {
        let marks = MarkSize {
            width: settings.alignment_width,
            thickness: settings.alignment_thickness,
        };
        let paper = settings.paper_size;
        alignment::check(paper, marks).map_err(JobError::Alignment)?;
        Some(alignment::alignment(paper, marks))
    } else {
        None
    };
    Ok(CutJob {
        name: mat.name.clone(),
        material: material.to_device(material_key),
        mat_size: size,
        paper_area: paper_area(settings.paper_size, size),
        passes,
        alignment,
    })
}

/// The paper's rectangle on the mat, limited to the mat.
fn paper_area(paper: Size, mat: Size) -> Rect {
    Rect::new(
        0.0,
        0.0,
        paper.width.min(mat.width),
        paper.height.min(mat.height),
    )
}

/// Flattens a path into polylines, one per subpath. Closed subpaths end where
/// they start; subpaths with fewer than two distinct points are dropped.
pub fn flatten_path(path: &BezPath, tolerance: f64) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let mut finish = |line: &mut Vec<Point>| {
        if line.len() >= 2 {
            out.push(std::mem::take(line));
        } else {
            line.clear();
        }
    };
    kurbo::flatten(path.elements().iter().copied(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            finish(&mut current);
            current.push(Point::new(p.x, p.y));
        }
        PathEl::LineTo(p) => {
            let p = Point::new(p.x, p.y);
            if current
                .last()
                .is_none_or(|last| last.distance(p) > SAME_POINT)
            {
                current.push(p);
            }
        }
        PathEl::ClosePath => {
            if let Some(&start) = current.first() {
                if current
                    .last()
                    .is_some_and(|l| l.distance(start) > SAME_POINT)
                {
                    current.push(start);
                }
            }
            finish(&mut current);
        }
        // `flatten` only emits lines.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    finish(&mut current);
    out
}

/// Keeps the parts of `paths` inside `rect`. A path crossing the edge is split
/// into open pieces; a closed path cut open by the edge is rejoined where it
/// started, so its pieces stay as few as possible.
pub fn clip_paths(paths: Vec<Vec<Point>>, rect: Rect) -> Vec<Vec<Point>> {
    let (x0, y0) = (rect.x, rect.y);
    let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
    let inside = |p: &Point| p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1;
    let mut out = Vec::new();
    for path in paths {
        if path.iter().all(inside) {
            out.push(path);
            continue;
        }
        let closed = is_closed(&path);
        let mut pieces: Vec<Vec<Point>> = Vec::new();
        let mut current: Vec<Point> = Vec::new();
        for seg in path.windows(2) {
            match clip_segment(seg[0], seg[1], x0, y0, x1, y1) {
                Some((a, b)) => {
                    let joins = current.last().is_some_and(|l| l.distance(a) <= SAME_POINT);
                    if !joins && current.len() > 1 {
                        pieces.push(std::mem::take(&mut current));
                    }
                    if !joins {
                        current = vec![a];
                    }
                    current.push(b);
                }
                None => {
                    if current.len() > 1 {
                        pieces.push(std::mem::take(&mut current));
                    }
                    current.clear();
                }
            }
        }
        if current.len() > 1 {
            pieces.push(current);
        }
        // A closed path that starts inside: its last piece runs into its first.
        if closed && pieces.len() > 1 && inside(&path[0]) {
            let first = pieces.remove(0);
            let last = pieces.last_mut().expect("more than one piece");
            last.extend(first.into_iter().skip(1));
        }
        out.extend(
            pieces
                .into_iter()
                .filter(|p| p.windows(2).any(|w| w[0].distance(w[1]) > SAME_POINT)),
        );
    }
    out
}

/// The part of segment `a`–`b` inside the rectangle (Liang–Barsky).
fn clip_segment(a: Point, b: Point, x0: f64, y0: f64, x1: f64, y1: f64) -> Option<(Point, Point)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - x0),
        (dx, x1 - a.x),
        (-dy, a.y - y0),
        (dy, y1 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    let at = |t: f64| Point::new(a.x + t * dx, a.y + t * dy);
    Some((
        if t0 > 0.0 { at(t0) } else { a },
        if t1 < 1.0 { at(t1) } else { b },
    ))
}

fn is_closed(path: &[Point]) -> bool {
    path.len() > 2 && path[0].distance(path[path.len() - 1]) <= SAME_POINT
}

/// Bounding box as (min x, min y, max x, max y).
fn bbox(path: &[Point]) -> (f64, f64, f64, f64) {
    path.iter().fold(
        (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ),
        |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
    )
}

/// Even-odd point-in-polygon test against a closed polyline.
fn point_in_polygon(p: Point, poly: &[Point]) -> bool {
    let mut inside = false;
    for w in poly.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Whether `inner` lies inside the closed path `outer`.
fn contains(outer: &[Point], inner: &[Point]) -> bool {
    if !is_closed(outer) {
        return false;
    }
    let (ox0, oy0, ox1, oy1) = bbox(outer);
    let (ix0, iy0, ix1, iy1) = bbox(inner);
    let within = ix0 >= ox0 && iy0 >= oy0 && ix1 <= ox1 && iy1 <= oy1;
    let strictly_smaller = (ix1 - ix0) < (ox1 - ox0) || (iy1 - iy0) < (oy1 - oy0);
    within && strictly_smaller && inner.iter().all(|p| point_in_polygon(*p, outer))
}

/// The point of `path` to start from when the tool is at `head`, and the
/// path rearranged to start there: any vertex of a closed path, either end of
/// an open one.
fn best_start(path: &[Point], head: Point) -> (f64, Vec<Point>) {
    if is_closed(path) {
        let ring = &path[..path.len() - 1];
        let (i, d) = ring
            .iter()
            .enumerate()
            .map(|(i, p)| (i, p.distance(head)))
            .fold(
                (0, f64::INFINITY),
                |best, c| if c.1 < best.1 { c } else { best },
            );
        let mut out: Vec<Point> = ring[i..].iter().chain(&ring[..i]).copied().collect();
        out.push(out[0]);
        (d, out)
    } else {
        let to_start = path[0].distance(head);
        let to_end = path[path.len() - 1].distance(head);
        if to_end < to_start {
            (to_end, path.iter().rev().copied().collect())
        } else {
            (to_start, path.to_vec())
        }
    }
}

/// Orders paths with a greedy nearest-neighbour tour from `head`. With
/// `inside_first`, a path is held back until every path inside it is done.
fn order_paths(paths: Vec<Vec<Point>>, mut head: Point, inside_first: bool) -> Vec<Vec<Point>> {
    let n = paths.len();
    // blockers[i] = number of unfinished paths inside path i.
    let mut inside_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut blockers = vec![0usize; n];
    if inside_first {
        for (i, outer) in paths.iter().enumerate() {
            for (j, inner) in paths.iter().enumerate() {
                if i != j && contains(outer, inner) {
                    inside_of[j].push(i);
                    blockers[i] += 1;
                }
            }
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let next = (0..n)
            .filter(|&i| !done[i] && blockers[i] == 0)
            .map(|i| (i, best_start(&paths[i], head)))
            .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
        // Containment is acyclic, so something is always ready; fall back to
        // any remaining path just in case.
        let (i, (_, path)) = next.unwrap_or_else(|| {
            let i = (0..n).find(|&i| !done[i]).expect("a path remains");
            (i, best_start(&paths[i], head))
        });
        done[i] = true;
        for &outer in &inside_of[i] {
            blockers[outer] = blockers[outer].saturating_sub(1);
        }
        head = *path.last().expect("paths have points");
        out.push(path);
    }
    out
}

/// Total tool-up travel between paths, starting from the mat origin.
pub fn travel_length(job: &CutJob) -> f64 {
    let mut head = Point::new(0.0, 0.0);
    let mut total = 0.0;
    for path in job.passes.iter().flat_map(|p| &p.paths) {
        total += head.distance(path[0]);
        head = *path.last().expect("paths have points");
    }
    total
}

/// Which tools a job uses, in pass order.
pub fn tools(job: &CutJob) -> Vec<ToolKind> {
    job.passes.iter().map(|p| p.tool).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Group, Instance, Mat, Node, Piece};
    use crate::{Color, Transform};

    fn piece(id: &str, path: &str, action: Action) -> Node {
        Node::Piece(Piece {
            id: id.into(),
            name: id.into(),
            path: path.into(),
            color: Color::BLACK,
            filled: false,
            action,
            canvas_transform: Transform::IDENTITY,
            image: None,
        })
    }

    /// One mat "m" with the given units placed at the given positions.
    fn project(nodes: Vec<Node>, placed: &[(&str, f64, f64)]) -> Project {
        let mut p = Project::new();
        p.nodes = nodes;
        let mut mat = Mat::new("Mat 1", None);
        mat.id = "m".into();
        let layout = &mut p.layouts[0];
        layout.mats = vec![mat];
        for (id, x, y) in placed {
            layout.instances.push(Instance::new(*id, "m", *x, *y));
        }
        p.validate().unwrap();
        p
    }

    fn build(p: &Project) -> Result<CutJob, JobError> {
        let layout = p.layouts[0].id.clone();
        build_job(
            p,
            &layout,
            "m",
            &CutSettings::default(),
            &MaterialLibrary::defaults(),
        )
    }

    const SQUARE: &str = "M0 0 L4 0 L4 4 L0 4 Z";
    const HOLE: &str = "M1 1 L2 1 L2 2 L1 2 Z";

    #[test]
    fn clips_to_the_margin() {
        let rect = Rect::new(0.0, 0.0, 2.0, 2.0);
        let pts = |v: &[(f64, f64)]| v.iter().map(|&(x, y)| Point::new(x, y)).collect::<Vec<_>>();
        // An open line crossing the right edge is cut at the edge.
        assert_eq!(
            clip_paths(vec![pts(&[(1.0, 1.0), (3.0, 1.0)])], rect),
            vec![pts(&[(1.0, 1.0), (2.0, 1.0)])]
        );
        // Entirely outside: dropped.
        assert!(clip_paths(vec![pts(&[(3.0, 3.0), (4.0, 3.0)])], rect).is_empty());
        // A closed square sticking out on the right starts inside, so its
        // two inside runs join into one open path.
        let square = pts(&[(1.0, 0.5), (3.0, 0.5), (3.0, 1.5), (1.0, 1.5), (1.0, 0.5)]);
        assert_eq!(
            clip_paths(vec![square], rect),
            vec![pts(&[(2.0, 1.5), (1.0, 1.5), (1.0, 0.5), (2.0, 0.5)])]
        );
    }

    #[test]
    fn draws_with_the_pen_first() {
        let p = project(
            vec![
                piece("outer", SQUARE, Action::Cut),
                piece("fold", "M0 0 L0 3", Action::Score),
                piece("title", "M0 0 L2 0", Action::Draw),
            ],
            &[("outer", 1.0, 1.0), ("fold", 6.0, 1.0), ("title", 1.0, 6.0)],
        );
        let job = build(&p).unwrap();
        assert_eq!(
            tools(&job),
            [ToolKind::Pen, ToolKind::Scorer, ToolKind::Blade]
        );
        assert_eq!(job.passes[0].paths.len(), 1);
    }

    #[test]
    fn scores_first_then_cuts_inside_out() {
        let p = project(
            vec![
                piece("outer", SQUARE, Action::Cut),
                piece("hole", HOLE, Action::Cut),
                piece("fold", "M0 0 L0 3", Action::Score),
                piece("guide", "M0 0 L5 0", Action::Guide),
            ],
            &[
                ("outer", 1.0, 1.0),
                ("hole", 2.0, 2.0),
                ("fold", 6.0, 1.0),
                ("guide", 1.0, 8.0),
            ],
        );
        let job = build(&p).unwrap();
        assert_eq!(tools(&job), [ToolKind::Scorer, ToolKind::Blade]);
        assert_eq!(job.material.name, "Medium Cardstock - 80 lb (216 gsm)");
        assert_eq!(job.material.key, "medium_cardstock");
        assert_eq!(job.mat_size, Size::new(12.0, 12.0));

        assert_eq!(
            job.passes[0].paths,
            [vec![Point::new(6.0, 1.0), Point::new(6.0, 4.0)]]
        );
        let cuts = &job.passes[1].paths;
        assert_eq!(cuts.len(), 2, "guide is not sent");
        // The hole (2..3) comes before the square around it (1..5).
        assert_eq!(bbox(&cuts[0]), (2.0, 2.0, 3.0, 3.0));
        assert_eq!(bbox(&cuts[1]), (1.0, 1.0, 5.0, 5.0));
        assert!(cuts.iter().all(|c| is_closed(c)));
        job.validate(&latticecut_device::Capabilities {
            mat_sizes: vec![],
            tool_slots: vec![latticecut_device::ToolSlot {
                name: "A".into(),
                kinds: vec![ToolKind::Blade, ToolKind::Scorer],
            }],
            force_range: None,
            loads_material: true,
            has_start_button: true,
            reports_position: false,
            reports_progress: false,
            scans: false,
        })
        .unwrap();
    }

    #[test]
    fn scan_alignment_adds_the_corner_marks() {
        let p = project(vec![piece("sq", SQUARE, Action::Cut)], &[("sq", 3.0, 3.0)]);
        assert_eq!(build(&p).unwrap().alignment, None);
        let mut p = p;
        p.cut_settings.scan_alignment = Some(true);
        let job = build(&p).unwrap();
        let marks = job.alignment.expect("alignment").marks;
        assert_eq!(marks.len(), 4);
        assert_eq!(marks[0].x_scans[0].start, Point::new(0.25, 1.0));
        // 12 x 12 paper: the bottom-right mark mirrors the top-left one.
        assert_eq!(marks[2].expected, Point::new(11.5, 11.5));
        // Marks too wide for the paper are an error.
        p.cut_settings.alignment_width = Some(5.0);
        assert!(matches!(build(&p), Err(JobError::Alignment(_))));
    }

    #[test]
    fn nearest_neighbour_start_points() {
        // Two closed squares and an open line; the tour should start at the
        // corner nearest the origin and continue to the closest next point.
        let p = project(
            vec![
                piece("far", SQUARE, Action::Cut),
                piece("near", SQUARE, Action::Cut),
                piece("line", "M0 0 L2 0", Action::Cut),
            ],
            &[("far", 7.0, 7.0), ("near", 1.0, 1.0), ("line", 7.0, 5.5)],
        );
        let job = build(&p).unwrap();
        let cuts = &job.passes[0].paths;
        assert_eq!(
            cuts[0][0],
            Point::new(1.0, 1.0),
            "nearest corner of the near square"
        );
        // After the near square (back at (1, 1)) the line's left end at (7, 5.5)
        // is closer than the far square's corner at (7, 7).
        assert_eq!(cuts[1], [Point::new(7.0, 5.5), Point::new(9.0, 5.5)]);
        // From (9, 5.5), the far square's nearest corner is (11, 7)... or (7, 7):
        // distances are equal-ish, so just check it starts on a corner.
        assert!(cuts[2][0].x == 7.0 || cuts[2][0].x == 11.0);
        assert!(travel_length(&job) > 0.0);
    }

    #[test]
    fn open_paths_run_from_the_nearer_end() {
        let p = project(
            vec![
                piece("a", "M0 0 L3 0", Action::Score),
                piece("b", "M0 0 L3 0", Action::Score),
            ],
            &[("a", 1.0, 1.0), ("b", 1.0, 2.0)],
        );
        let job = build(&p).unwrap();
        let s = &job.passes[0].paths;
        assert_eq!(s[0], [Point::new(1.0, 1.0), Point::new(4.0, 1.0)]);
        // From (4, 1), b's right end is nearer, so b runs right to left.
        assert_eq!(s[1], [Point::new(4.0, 2.0), Point::new(1.0, 2.0)]);
    }

    #[test]
    fn curves_flatten_within_tolerance() {
        // A circle of radius 1 from four cubic arcs.
        let k = 0.552_284_75;
        let circle = format!(
            "M1 0 C1 {k} {k} 1 0 1 C-{k} 1 -1 {k} -1 0 C-1 -{k} -{k} -1 0 -1 C{k} -1 1 -{k} 1 0 Z"
        );
        let p = project(vec![piece("c", &circle, Action::Cut)], &[("c", 2.0, 2.0)]);
        let job = build(&p).unwrap();
        let ring = &job.passes[0].paths[0];
        assert!(ring.len() > 16, "curved, so many points: {}", ring.len());
        assert!(is_closed(ring));
        for pt in ring {
            let r = pt.distance(Point::new(3.0, 3.0));
            assert!((r - 1.0).abs() < 0.003, "radius {r}");
        }
    }

    #[test]
    fn copies_and_attachments_are_all_cut() {
        let mut p = project(
            vec![
                piece("tag", SQUARE, Action::Cut),
                Node::Group(Group {
                    id: "card".into(),
                    name: "card".into(),
                    attached: true,
                    canvas_transform: Transform::IDENTITY,
                    children: vec![
                        piece("card-outline", SQUARE, Action::Cut),
                        piece("card-fold", "M2 0 L2 4", Action::Score),
                    ],
                }),
            ],
            &[("tag", 1.0, 1.0), ("tag", 6.0, 1.0), ("card", 1.0, 6.0)],
        );
        let job = build(&p).unwrap();
        assert_eq!(job.passes[0].paths.len(), 1, "one score from the card");
        assert_eq!(
            job.passes[1].paths.len(),
            3,
            "two tags and the card outline"
        );

        // A rotated copy is cut rotated.
        p.layouts[0].instances[1].rotation = 90.0;
        let job = build(&p).unwrap();
        let rotated = job.passes[1]
            .paths
            .iter()
            .find(|path| bbox(path).0 < 6.0 && bbox(path).0 > 1.5)
            .expect("rotated tag about (6, 1) spans x 2..6");
        assert_eq!(bbox(rotated), (2.0, 1.0, 6.0, 5.0));
    }

    #[test]
    fn settings_cascade_picks_tools_and_material() {
        let mut p = project(
            vec![
                piece("a", SQUARE, Action::Cut),
                piece("b", "M0 0 L1 0", Action::Score),
            ],
            &[("a", 1.0, 1.0), ("b", 6.0, 1.0)],
        );
        p.layouts[0].cut_settings.material = Some("light_cardstock".into());
        p.layouts[0].mats[0].cut_settings.cut_tool = Some(ToolKind::Pen);
        p.layouts[0].mats[0].cut_settings.score_tool = Some(ToolKind::Pen);
        p.layouts[0].mats[0].cut_settings.paper_size = Some(Size::new(8.5, 11.0));
        let job = build(&p).unwrap();
        assert_eq!(job.material.key, "light_cardstock");
        let library = MaterialLibrary::defaults();
        let (_, preset) = library.get("light_cardstock").unwrap();
        assert_eq!(job.material.force, preset.force);
        assert_eq!(tools(&job), [ToolKind::Pen, ToolKind::Pen]);
        assert_eq!(job.paper_area, Rect::new(0.0, 0.0, 8.5, 11.0));
    }

    #[test]
    fn errors() {
        let p = project(
            vec![piece("g", "M0 0 L1 0", Action::Guide)],
            &[("g", 1.0, 1.0)],
        );
        assert_eq!(build(&p), Err(JobError::Empty));

        for action in [Action::None, Action::Palette] {
            let p = project(vec![piece("h", SQUARE, action)], &[("h", 1.0, 1.0)]);
            assert_eq!(build(&p), Err(JobError::Empty), "{action:?} is not sent");
        }

        let mut p = project(vec![piece("a", SQUARE, Action::Cut)], &[("a", 1.0, 1.0)]);
        p.cut_settings.material = Some("Unobtainium".into());
        assert_eq!(
            build(&p),
            Err(JobError::UnknownMaterial("Unobtainium".into()))
        );

        let layout = p.layouts[0].id.clone();
        let app = CutSettings::default();
        let lib = MaterialLibrary::defaults();
        assert_eq!(
            build_job(&p, &layout, "nope", &app, &lib),
            Err(JobError::UnknownMat("nope".into()))
        );
        assert_eq!(
            build_job(&p, "nope", "m", &app, &lib),
            Err(JobError::UnknownLayout("nope".into()))
        );
    }

    #[test]
    fn flatten_drops_degenerate_subpaths() {
        let path = BezPath::from_svg("M0 0 M1 1 L1 1 M2 2 L3 3").unwrap();
        assert_eq!(
            flatten_path(&path, 0.01),
            [vec![Point::new(2.0, 2.0), Point::new(3.0, 3.0)]]
        );
    }
}
