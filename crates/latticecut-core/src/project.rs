//! The project document: a tree of pieces and groups, plus layouts that place
//! copies of those pieces onto mats.
//!
//! In a layout, the placeable *units* are pieces and attachments. A group
//! marked [`Group::attached`] is placed as one unit with everything inside it;
//! other groups only organize the canvas, and their pieces are placed one by
//! one. Each placement is an [`Instance`]: a copy of a unit on a mat, with its
//! own position, rotation and flip. A unit's shape (including any scaling)
//! comes from the canvas; an instance's flip mirrors that one copy only.

use std::collections::{HashMap, HashSet};

use kurbo::{Affine, BezPath, Point};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use latticecut_device::Size;

use crate::settings::{CutSettings, CutSettingsOverride};
use crate::{Color, Transform};

/// Value of [`Project::format`] in every project file.
pub const FORMAT: &str = "latticecut";

/// Newest schema version this build reads and the one it writes.
pub const SCHEMA_VERSION: u32 = 1;

/// Creates a new unique id for a node, layout, mat or instance.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A project (`.lcut` file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Project {
    /// Always [`FORMAT`].
    pub format: String,
    /// Schema version the file was written with.
    pub schema_version: u32,
    /// Project-level cut settings, over the app defaults.
    #[serde(default)]
    pub cut_settings: CutSettingsOverride,
    /// Top-level nodes, in display order.
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// Layouts. A new project has one.
    #[serde(default)]
    pub layouts: Vec<Layout>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            schema_version: SCHEMA_VERSION,
            cut_settings: CutSettingsOverride::default(),
            nodes: Vec::new(),
            layouts: vec![Layout::new("Layout 1")],
        }
    }
}

/// What the machine does with a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Cut through.
    #[default]
    Cut,
    /// Score (fold line).
    Score,
    /// Drawn with the pen.
    Draw,
    /// Shown for reference only; never sent to the machine.
    Guide,
    /// Printed before cutting (print then cut) on both sides of the paper,
    /// mirrored on the back; never sent to the cutter.
    Print,
    /// Printed on the front of the paper only.
    PrintFront,
    /// Printed on the back of the paper only.
    PrintBack,
    /// Kept in the file only: never shown in layouts, never sent.
    None,
    /// Names its color in the file's palette (the piece's name is the
    /// color's name): never shown in layouts, never sent.
    Palette,
}

impl Action {
    /// Whether the piece is printed rather than cut or scored.
    pub fn is_print(self) -> bool {
        matches!(self, Action::Print | Action::PrintFront | Action::PrintBack)
    }

    /// Whether pieces with this action are left out of layouts.
    pub fn is_hidden_in_layout(self) -> bool {
        matches!(self, Action::None | Action::Palette)
    }
}

/// A node in the piece tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    /// A group of nodes.
    Group(Group),
    /// A vector path.
    Piece(Piece),
}

/// A named group of nodes. Its transform applies to all its children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Group {
    /// Unique id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Whether the group is an attachment: placed on mats as one unit, so
    /// its pieces keep their relative positions.
    #[serde(default)]
    pub attached: bool,
    /// Placement in the free-form canvas, relative to the parent.
    #[serde(default)]
    pub canvas_transform: Transform,
    /// Child nodes, in display order.
    #[serde(default)]
    pub children: Vec<Node>,
}

/// A picture shown (and later printed) inside a piece.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PieceImage {
    /// The picture: a data URI for embedded images, or the absolute path of
    /// a linked image file.
    pub href: String,
    /// Width of the image box before `matrix`.
    pub width: f64,
    /// Height of the image box before `matrix`.
    pub height: f64,
    /// Affine `[a, b, c, d, e, f]` (as in SVG `matrix()`) from the image box
    /// to the piece's local coordinates.
    pub matrix: [f64; 6],
}

/// A vector path the machine cuts, scores, or shows as a guide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Piece {
    /// Unique id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// SVG path data (`d` attribute) in the piece's local coordinates, inches.
    pub path: String,
    /// The piece's one color: drawn as its fill when `filled`, else as its
    /// outline. Also used to assign pieces to mats.
    #[serde(default)]
    pub color: Color,
    /// Whether the piece is drawn filled (fill only, no outline) rather than
    /// as an outline.
    #[serde(default)]
    pub filled: bool,
    /// What the machine does with the piece.
    #[serde(default)]
    pub action: Action,
    /// Placement in the free-form canvas, relative to the parent.
    #[serde(default)]
    pub canvas_transform: Transform,
    /// Picture drawn in the piece; its outline is `path`.
    #[serde(default)]
    pub image: Option<PieceImage>,
}

impl Node {
    /// The node's id.
    pub fn id(&self) -> &str {
        match self {
            Node::Group(g) => &g.id,
            Node::Piece(p) => &p.id,
        }
    }

    /// The node's display name.
    pub fn name(&self) -> &str {
        match self {
            Node::Group(g) => &g.name,
            Node::Piece(p) => &p.name,
        }
    }

    /// The node's transform in the free-form canvas.
    pub fn canvas_transform(&self) -> &Transform {
        match self {
            Node::Group(g) => &g.canvas_transform,
            Node::Piece(p) => &p.canvas_transform,
        }
    }

    /// Child nodes; empty for a piece.
    pub fn children(&self) -> &[Node] {
        match self {
            Node::Group(g) => &g.children,
            Node::Piece(_) => &[],
        }
    }

    /// The piece, if this node is one.
    pub fn as_piece(&self) -> Option<&Piece> {
        match self {
            Node::Piece(p) => Some(p),
            Node::Group(_) => None,
        }
    }

    /// Whether this node is an attachment group.
    pub fn is_attached(&self) -> bool {
        matches!(self, Node::Group(g) if g.attached)
    }

    /// Every piece in this subtree, depth first.
    pub fn pieces(&self) -> Vec<&Piece> {
        let mut out = Vec::new();
        collect_pieces(self, &mut out);
        out
    }
}

fn collect_pieces<'a>(node: &'a Node, out: &mut Vec<&'a Piece>) {
    match node {
        Node::Piece(p) => out.push(p),
        Node::Group(g) => g.children.iter().for_each(|c| collect_pieces(c, out)),
    }
}

/// One arrangement of copies of units onto mats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Layout {
    /// Unique id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Layout-level cut settings, over the project's.
    #[serde(default)]
    pub cut_settings: CutSettingsOverride,
    /// Mats, in cutting order.
    #[serde(default)]
    pub mats: Vec<Mat>,
    /// Copies of units placed on mats. A unit with no instance is left out of
    /// this layout.
    #[serde(default)]
    pub instances: Vec<Instance>,
}

impl Layout {
    /// Creates a layout with one empty, uncolored mat.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            cut_settings: CutSettingsOverride::default(),
            mats: vec![Mat::new("Mat 1", None)],
            instances: Vec::new(),
        }
    }

    /// Looks up a mat by id.
    pub fn mat(&self, id: &str) -> Option<&Mat> {
        self.mats.iter().find(|m| m.id == id)
    }

    /// Instances on `mat_id`, in drawing order.
    pub fn instances_on<'a>(&'a self, mat_id: &'a str) -> impl Iterator<Item = &'a Instance> {
        self.instances.iter().filter(move |i| i.mat_id == mat_id)
    }
}

/// A copy of a unit (piece or attachment) placed on a mat.
///
/// The unit keeps its canvas shape. It is positioned by moving the top-left
/// corner of its canvas control-point bounds ([`Project::unit_origin`]) to
/// (`x`, `y`) on the mat, then rotating about that point. A flipped instance
/// is first mirrored top to bottom about that point (a left-to-right flip is
/// that plus a half turn). There is no scale: layouts can't resize pieces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Instance {
    /// Unique id within the layout.
    pub id: String,
    /// The unit placed: a piece or attachment group.
    pub node_id: String,
    /// Mat the copy is on.
    pub mat_id: String,
    /// Horizontal position on the mat, inches.
    #[serde(default)]
    pub x: f64,
    /// Vertical position on the mat, inches.
    #[serde(default)]
    pub y: f64,
    /// Rotation in degrees (clockwise on screen).
    #[serde(default)]
    pub rotation: f64,
    /// Whether this copy is mirrored top to bottom (before rotating). New
    /// instances are unflipped: they look like the unit on the canvas.
    #[serde(default)]
    pub flipped: bool,
}

impl Instance {
    /// Creates an unrotated instance of `node_id` at (`x`, `y`) on `mat_id`.
    pub fn new(node_id: impl Into<String>, mat_id: impl Into<String>, x: f64, y: f64) -> Self {
        Self {
            id: new_id(),
            node_id: node_id.into(),
            mat_id: mat_id.into(),
            x,
            y,
            rotation: 0.0,
            flipped: false,
        }
    }
}

/// One mat in a layout. The mat size comes from the cut-settings cascade; the
/// paper sits in the mat's top-left corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Mat {
    /// Unique id within the layout.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Color of the material, for display and color-based assignment.
    #[serde(default)]
    pub color: Option<Color>,
    /// Picture of the material (data URI), shown instead of the color.
    #[serde(default)]
    pub image: Option<String>,
    /// Mat-level cut settings, over the layout's.
    #[serde(default)]
    pub cut_settings: CutSettingsOverride,
    /// Whether this mat has been cut.
    #[serde(default)]
    pub completed: bool,
    /// Copies of every placed instance turned about the paper's center.
    #[serde(default)]
    pub symmetry: MatSymmetry,
}

/// Rotational symmetry of a mat: each instance on it also appears turned
/// about the center of the paper, as if the mat were a kaleidoscope. The
/// copies aren't stored; they follow their instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MatSymmetry {
    /// Only the instances themselves.
    #[default]
    None,
    /// Each instance plus a copy turned half a turn.
    HalfTurn,
    /// Each instance plus copies turned one, two and three quarter turns.
    /// Square paper only; on other paper it acts as [`MatSymmetry::HalfTurn`].
    QuarterTurn,
}

impl MatSymmetry {
    /// How many times each instance appears on paper of size `paper`
    /// (itself included): 1, 2 or 4.
    pub fn turns(self, paper: Size) -> usize {
        match self {
            Self::None => 1,
            Self::HalfTurn => 2,
            Self::QuarterTurn if (paper.width - paper.height).abs() < 1e-9 => 4,
            Self::QuarterTurn => 2,
        }
    }

    /// `instance` and its copies on paper of size `paper`, in turn order.
    /// Copies keep the instance's id and flip.
    pub fn copies(self, instance: &Instance, paper: Size) -> Vec<Instance> {
        let turns = self.turns(paper);
        let center = Point::new(paper.width / 2.0, paper.height / 2.0);
        (0..turns)
            .map(|k| {
                let angle = 360.0 * k as f64 / turns as f64;
                let p = Affine::rotate_about(angle.to_radians(), center)
                    * Point::new(instance.x, instance.y);
                Instance {
                    x: p.x,
                    y: p.y,
                    rotation: instance.rotation + angle,
                    ..instance.clone()
                }
            })
            .collect()
    }
}

impl Mat {
    /// Creates a mat with no cut-settings overrides.
    pub fn new(name: impl Into<String>, color: Option<Color>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            color,
            image: None,
            cut_settings: CutSettingsOverride::default(),
            completed: false,
            symmetry: MatSymmetry::None,
        }
    }
}

impl Project {
    /// Creates an empty project with one layout.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every node with its parent's id, depth first in display order.
    pub fn walk(&self) -> Vec<(Option<&str>, &Node)> {
        fn visit<'a>(
            nodes: &'a [Node],
            parent: Option<&'a str>,
            out: &mut Vec<(Option<&'a str>, &'a Node)>,
        ) {
            for node in nodes {
                out.push((parent, node));
                visit(node.children(), Some(node.id()), out);
            }
        }
        let mut out = Vec::new();
        visit(&self.nodes, None, &mut out);
        out
    }

    /// Looks up a node by id.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.walk()
            .into_iter()
            .map(|(_, n)| n)
            .find(|n| n.id() == id)
    }

    /// Every piece, depth first in display order.
    pub fn pieces(&self) -> Vec<&Piece> {
        self.walk()
            .into_iter()
            .filter_map(|(_, n)| n.as_piece())
            .collect()
    }

    /// Looks up a layout by id.
    pub fn layout(&self, id: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.id == id)
    }

    /// The units placed in layouts, depth first: top-most attachment groups,
    /// and pieces that are not inside an attachment.
    pub fn layout_units(&self) -> Vec<&Node> {
        fn visit<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
            for node in nodes {
                match node {
                    Node::Group(g) if !g.attached => visit(&g.children, out),
                    _ => out.push(node),
                }
            }
        }
        let mut out = Vec::new();
        visit(&self.nodes, &mut out);
        out
    }

    /// Each node's canvas world transform: its parent's world transform times
    /// its own.
    pub fn canvas_transforms(&self) -> HashMap<String, Affine> {
        fn visit(nodes: &[Node], parent: Affine, out: &mut HashMap<String, Affine>) {
            for node in nodes {
                let world = parent * node.canvas_transform().affine();
                out.insert(node.id().to_owned(), world);
                visit(node.children(), world, out);
            }
        }
        let mut out = HashMap::new();
        visit(&self.nodes, Affine::IDENTITY, &mut out);
        out
    }

    /// The anchor point of a unit: the top-left corner of the bounds of all
    /// its path points (including curve control points) in canvas
    /// coordinates. Control points rather than the exact outline keep this
    /// easy to reproduce identically in the frontend.
    pub fn unit_origin(&self, node: &Node, canvas: &HashMap<String, Affine>) -> Option<Point> {
        let mut min: Option<Point> = None;
        for piece in node.pieces() {
            let Ok(path) = BezPath::from_svg(&piece.path) else {
                continue;
            };
            let world = canvas.get(&piece.id).copied().unwrap_or_default();
            for el in path.elements() {
                for p in element_points(el) {
                    let q = world * p;
                    min = Some(match min {
                        Some(m) => Point::new(m.x.min(q.x), m.y.min(q.y)),
                        None => q,
                    });
                }
            }
        }
        min
    }

    /// The mat transform of an instance, given its unit's origin: unit canvas
    /// coordinates to mat coordinates.
    pub fn instance_affine(instance: &Instance, origin: Point) -> Affine {
        let flip = if instance.flipped { -1.0 } else { 1.0 };
        Affine::translate((instance.x, instance.y))
            * Affine::rotate(instance.rotation.to_radians())
            * Affine::scale_non_uniform(1.0, flip)
            * Affine::translate(-origin.to_vec2())
    }

    /// Every piece on a mat with its transform from piece-local to mat
    /// coordinates (pieces hidden in layouts left out), in instance order, each instance followed by its
    /// symmetric copies (see [`MatSymmetry`]) on paper of size `paper`.
    /// Instances of unknown nodes, and an unknown mat, give nothing.
    pub fn mat_pieces<'a>(
        &'a self,
        layout: &'a Layout,
        mat_id: &str,
        paper: Size,
    ) -> Vec<(&'a Piece, Affine)> {
        let Some(mat) = layout.mat(mat_id) else {
            return Vec::new();
        };
        let canvas = self.canvas_transforms();
        let mut out = Vec::new();
        for instance in layout.instances_on(mat_id) {
            let Some(unit) = self.node(&instance.node_id) else {
                continue;
            };
            let origin = self.unit_origin(unit, &canvas).unwrap_or(Point::ORIGIN);
            for copy in mat.symmetry.copies(instance, paper) {
                let placed = Self::instance_affine(&copy, origin);
                for piece in unit.pieces() {
                    if piece.action.is_hidden_in_layout() {
                        continue;
                    }
                    let world = canvas.get(&piece.id).copied().unwrap_or_default();
                    out.push((piece, placed * world));
                }
            }
        }
        out
    }

    /// Resolves the cut settings for a mat: app, then project, then layout,
    /// then mat.
    pub fn cut_settings_for(&self, app: &CutSettings, layout: &Layout, mat: &Mat) -> CutSettings {
        app.resolve(&[&self.cut_settings, &layout.cut_settings, &mat.cut_settings])
    }

    /// Checks the project's internal references.
    ///
    /// # Errors
    ///
    /// A description of the first problem: a duplicate node, layout, mat or
    /// instance id, or an instance of something that isn't a unit or on an
    /// unknown mat.
    pub fn validate(&self) -> Result<(), String> {
        let mut node_ids = HashSet::new();
        for (_, node) in self.walk() {
            if !node_ids.insert(node.id()) {
                return Err(format!("duplicate node id {:?}", node.id()));
            }
        }
        let units: HashSet<&str> = self.layout_units().into_iter().map(Node::id).collect();
        let mut layout_ids = HashSet::new();
        for layout in &self.layouts {
            if !layout_ids.insert(layout.id.as_str()) {
                return Err(format!("duplicate layout id {:?}", layout.id));
            }
            let mut mat_ids = HashSet::new();
            for mat in &layout.mats {
                if !mat_ids.insert(mat.id.as_str()) {
                    return Err(format!(
                        "layout {:?}: duplicate mat id {:?}",
                        layout.name, mat.id
                    ));
                }
            }
            let mut instance_ids = HashSet::new();
            for inst in &layout.instances {
                if !instance_ids.insert(inst.id.as_str()) {
                    return Err(format!(
                        "layout {:?}: duplicate instance id {:?}",
                        layout.name, inst.id
                    ));
                }
                if !units.contains(inst.node_id.as_str()) {
                    return Err(format!(
                        "layout {:?}: instance of {:?}, which is not a piece or attachment",
                        layout.name, inst.node_id
                    ));
                }
                if !mat_ids.contains(inst.mat_id.as_str()) {
                    return Err(format!(
                        "layout {:?}: instance on unknown mat {:?}",
                        layout.name, inst.mat_id
                    ));
                }
            }
        }
        Ok(())
    }
}

/// End and control points of a path element.
fn element_points(el: &kurbo::PathEl) -> Vec<Point> {
    use kurbo::PathEl;
    match *el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
        PathEl::QuadTo(a, b) => vec![a, b],
        PathEl::CurveTo(a, b, c) => vec![a, b, c],
        PathEl::ClosePath => vec![],
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use latticecut_device::{Rect, Size, ToolKind};

    pub(crate) fn piece(id: &str, color: Color) -> Node {
        Node::Piece(Piece {
            id: id.into(),
            name: format!("piece {id}"),
            path: "M0 0 L1 0 L1 1 Z".into(),
            color,
            filled: false,
            action: Action::Cut,
            canvas_transform: Transform::IDENTITY,
            image: None,
        })
    }

    pub(crate) fn group(id: &str, attached: bool, children: Vec<Node>) -> Node {
        Node::Group(Group {
            id: id.into(),
            name: id.into(),
            attached,
            canvas_transform: Transform::translate(1.0, 1.0),
            children,
        })
    }

    /// Group `g` (offset (1, 1)) holding piece `a` and attachment `t`
    /// (offset (1, 1) more) with pieces `t1`, `t2`; top-level piece `c`.
    /// One layout with a red and a blue mat; `a` on red twice, `t` on blue.
    pub(crate) fn sample() -> Project {
        let red = Color::rgb(255, 0, 0);
        let blue = Color::rgb(0, 0, 255);
        let mut t2 = piece("t2", blue);
        if let Node::Piece(p) = &mut t2 {
            p.canvas_transform = Transform::translate(2.0, 0.0);
        }
        let mut project = Project::new();
        project.nodes = vec![
            group(
                "g",
                false,
                vec![
                    piece("a", red),
                    group("t", true, vec![piece("t1", blue), t2]),
                ],
            ),
            piece("c", red),
        ];
        let layout = &mut project.layouts[0];
        let mut red_mat = Mat::new("Red", Some(red));
        red_mat.id = "m-red".into();
        let mut blue_mat = Mat::new("Blue", Some(blue));
        blue_mat.id = "m-blue".into();
        blue_mat.cut_settings.cut_tool = Some(ToolKind::Pen);
        layout.mats = vec![red_mat, blue_mat];
        layout.instances = vec![
            Instance::new("a", "m-red", 1.0, 1.0),
            Instance::new("a", "m-red", 3.0, 1.0),
            Instance::new("t", "m-blue", 1.0, 2.0),
        ];
        project
    }

    #[test]
    fn walk_is_depth_first_with_parents() {
        let project = sample();
        let walked: Vec<_> = project
            .walk()
            .into_iter()
            .map(|(parent, n)| (parent, n.id()))
            .collect();
        assert_eq!(
            walked,
            [
                (None, "g"),
                (Some("g"), "a"),
                (Some("g"), "t"),
                (Some("t"), "t1"),
                (Some("t"), "t2"),
                (None, "c")
            ]
        );
        assert_eq!(project.pieces().len(), 4);
        assert_eq!(project.node("t1").unwrap().name(), "piece t1");
    }

    #[test]
    fn units_stop_at_attachments() {
        let project = sample();
        let ids: Vec<_> = project.layout_units().into_iter().map(Node::id).collect();
        assert_eq!(ids, ["a", "t", "c"]);
    }

    #[test]
    fn canvas_transforms_compose_parent_then_child() {
        let canvas = sample().canvas_transforms();
        assert_eq!(canvas["a"] * Point::ORIGIN, Point::new(1.0, 1.0));
        assert_eq!(canvas["t2"] * Point::ORIGIN, Point::new(4.0, 2.0));
    }

    #[test]
    fn unit_origin_is_top_left_of_control_points() {
        let project = sample();
        let canvas = project.canvas_transforms();
        let t = project.node("t").unwrap();
        assert_eq!(project.unit_origin(t, &canvas), Some(Point::new(2.0, 2.0)));

        let mut curved = project.clone();
        if let Node::Piece(p) = &mut curved.nodes[1] {
            // Control point (0.5, -1) sticks out above the curve itself.
            p.path = "M0 0 Q0.5 -1 1 0".into();
        }
        let canvas = curved.canvas_transforms();
        let c = curved.node("c").unwrap();
        assert_eq!(curved.unit_origin(c, &canvas), Some(Point::new(0.0, -1.0)));
    }

    #[test]
    fn symmetric_mats_add_turned_copies() {
        let mut project = sample();
        project.layouts[0].mats[0].symmetry = MatSymmetry::HalfTurn;
        let square = Size::new(12.0, 12.0);
        let layout = &project.layouts[0];
        let red = project.mat_pieces(layout, "m-red", square);
        assert_eq!(
            red.len(),
            4,
            "two instances of a, each with a half-turn copy"
        );
        // (1, 1) turned half a turn about (6, 6).
        let p = red[1].1 * Point::ORIGIN;
        assert!(
            (p.x - 11.0).abs() < 1e-9 && (p.y - 11.0).abs() < 1e-9,
            "{p:?}"
        );

        let quarter = MatSymmetry::QuarterTurn;
        let inst = Instance::new("a", "m-red", 1.0, 2.0);
        let copies = quarter.copies(&inst, square);
        assert_eq!(copies.len(), 4);
        assert_eq!(copies[1].rotation, 90.0);
        assert!(
            (copies[1].x - 10.0).abs() < 1e-9 && (copies[1].y - 1.0).abs() < 1e-9,
            "{:?}",
            copies[1]
        );
        // Quarter turns need square paper.
        assert_eq!(quarter.turns(Size::new(12.0, 24.0)), 2);
        assert_eq!(MatSymmetry::None.copies(&inst, square), vec![inst]);
    }

    #[test]
    fn mat_pieces_place_each_copy() {
        let project = sample();
        let layout = &project.layouts[0];

        let red = project.mat_pieces(layout, "m-red", Size::new(12.0, 12.0));
        assert_eq!(red.len(), 2, "two copies of a");
        let corners: Vec<_> = red.iter().map(|(_, m)| *m * Point::ORIGIN).collect();
        assert_eq!(corners, [Point::new(1.0, 1.0), Point::new(3.0, 1.0)]);

        // The attachment keeps its pieces' relative positions.
        let blue = project.mat_pieces(layout, "m-blue", Size::new(12.0, 12.0));
        let names: Vec<_> = blue.iter().map(|(p, _)| p.id.as_str()).collect();
        assert_eq!(names, ["t1", "t2"]);
        assert_eq!(blue[0].1 * Point::ORIGIN, Point::new(1.0, 2.0));
        assert_eq!(blue[1].1 * Point::ORIGIN, Point::new(3.0, 2.0));
    }

    #[test]
    fn instance_rotation_turns_about_the_origin() {
        let mut inst = Instance::new("x", "m", 5.0, 5.0);
        inst.rotation = 90.0;
        let m = Project::instance_affine(&inst, Point::new(1.0, 1.0));
        let p = m * Point::new(2.0, 1.0);
        assert!((p - Point::new(5.0, 6.0)).hypot() < 1e-9);
    }

    #[test]
    fn flipped_instance_mirrors_before_rotating() {
        let mut inst = Instance::new("x", "m", 5.0, 5.0);
        inst.flipped = true;
        let m = Project::instance_affine(&inst, Point::new(1.0, 1.0));
        assert!((m * Point::new(1.0, 2.0) - Point::new(5.0, 4.0)).hypot() < 1e-9);
        inst.rotation = 90.0;
        let m = Project::instance_affine(&inst, Point::new(1.0, 1.0));
        assert!((m * Point::new(1.0, 2.0) - Point::new(6.0, 5.0)).hypot() < 1e-9);
    }

    #[test]
    fn instances_from_older_files_are_unflipped() {
        let inst: Instance = serde_json::from_str(
            r#"{"id":"i","node_id":"n","mat_id":"m","x":1,"y":2,"rotation":0}"#,
        )
        .unwrap();
        assert!(!inst.flipped);
    }

    #[test]
    fn usable_area_insets_margin() {
        let settings = CutSettings {
            paper_size: Size::new(8.5, 11.0),
            margin: 0.5,
            ..CutSettings::default()
        };
        assert_eq!(settings.usable_area(), Rect::new(0.5, 0.5, 7.5, 10.0));
    }

    #[test]
    fn validate_catches_bad_references() {
        assert_eq!(sample().validate(), Ok(()));

        let mut p = sample();
        p.nodes.push(piece("a", Color::BLACK));
        assert!(p.validate().unwrap_err().contains("duplicate node id"));

        let mut p = sample();
        p.layouts[0]
            .instances
            .push(Instance::new("ghost", "m-red", 0.0, 0.0));
        assert!(p
            .validate()
            .unwrap_err()
            .contains("not a piece or attachment"));

        let mut p = sample();
        p.layouts[0]
            .instances
            .push(Instance::new("t1", "m-red", 0.0, 0.0));
        assert!(
            p.validate()
                .unwrap_err()
                .contains("not a piece or attachment"),
            "pieces inside an attachment are not placed on their own"
        );

        let mut p = sample();
        p.layouts[0].instances[0].mat_id = "nope".into();
        assert!(p.validate().unwrap_err().contains("unknown mat"));

        let mut p = sample();
        let dup = p.layouts[0].instances[0].clone();
        p.layouts[0].instances.push(dup);
        assert!(p.validate().unwrap_err().contains("duplicate instance id"));

        let mut p = sample();
        let dup = p.layouts[0].mats[0].clone();
        p.layouts[0].mats.push(dup);
        assert!(p.validate().unwrap_err().contains("duplicate mat id"));
    }

    #[test]
    fn mat_cut_settings_override_layout_and_project() {
        let mut project = sample();
        project.cut_settings.material = Some("Vinyl".into());
        project.layouts[0].cut_settings.mat_size = Some(Size::new(12.0, 24.0));
        let app = CutSettings::default();
        let layout = &project.layouts[0];

        let red = project.cut_settings_for(&app, layout, &layout.mats[0]);
        assert_eq!(red.material, "Vinyl");
        assert_eq!(red.mat_size, Size::new(12.0, 24.0));
        assert_eq!(red.cut_tool, ToolKind::Blade);

        let blue = project.cut_settings_for(&app, layout, &layout.mats[1]);
        assert_eq!(blue.cut_tool, ToolKind::Pen);
    }
}
