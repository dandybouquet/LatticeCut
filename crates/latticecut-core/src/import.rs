//! SVG import.
//!
//! `usvg` normalizes the document: shapes become paths, `use` is expanded,
//! styles and units are resolved and the viewBox is folded into the
//! transforms. `roxmltree` reads the Inkscape labels that `usvg` drops.
//!
//! Each path becomes a [`Piece`] whose path data is in inches, with the
//! piece's top-left corner at its local origin and its position in the
//! canvas transform. Each `<g>` (including Inkscape layers) becomes a
//! [`Group`] with an identity transform, since all transforms are baked into
//! the pieces. Raster images become print pieces outlined by their box, or
//! are cut up between the cut pieces if marked as masked prints.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use kurbo::{Affine, BezPath, PathEl, Shape};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;
use usvg::tiny_skia_path::PathSegment;

use crate::mask::{attach_masked_prints, MaskedPrint};
use crate::project::{new_id, Action, Group, Node, Piece, PieceImage, Project};
use crate::settings::{ImportRegexes, DEFAULT_MASKED_BLEED};
use crate::{Color, Transform};

/// CSS pixels per inch; `usvg` resolves all lengths to CSS pixels.
const PX_PER_INCH: f64 = 96.0;

const INKSCAPE_NS: &str = "http://www.inkscape.org/namespaces/inkscape";
const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const SHAPE_TAGS: [&str; 7] = [
    "path", "rect", "circle", "ellipse", "line", "polyline", "polygon",
];

/// Names of a clone's source groups and shapes, in document order, used to
/// name the copies usvg makes (they have no ids of their own).
#[derive(Default)]
struct CloneNames {
    /// Action set by the source's own name or its nearest ancestor's.
    action: Option<Action>,
    /// Whether the source, or a group it is in, is named as a masked print.
    mask: bool,
    groups: Vec<Option<String>>,
    /// Each shape's name, and the action its own name or a group inside
    /// the source names.
    shapes: Vec<(Option<String>, Option<Action>)>,
}

impl CloneNames {
    /// Collects names from `source` and everything inside it.
    fn of(
        source: roxmltree::Node<'_, '_>,
        labels: &HashMap<String, String>,
        rules: &LabelRules,
    ) -> Self {
        let mut names = Self {
            action: source
                .ancestors()
                .filter(|n| n.is_element())
                .find_map(|n| element_name(n, labels).and_then(|name| rules.action(&name))),
            mask: source
                .ancestors()
                .filter(|n| n.is_element())
                .filter_map(|n| element_name(n, labels))
                .any(|name| rules.is_mask(&name)),
            ..Self::default()
        };
        for n in source.descendants().filter(|n| n.is_element()) {
            let name = element_name(n, labels);
            match n.tag_name().name() {
                "g" => names.groups.push(name),
                t if SHAPE_TAGS.contains(&t) => {
                    let action = n
                        .ancestors()
                        .take_while(|a| *a != source)
                        .chain(std::iter::once(source))
                        .find_map(|a| element_name(a, labels).and_then(|m| rules.action(&m)));
                    names.shapes.push((name, action));
                }
                _ => {}
            }
        }
        names
    }

    /// Renames `nodes` (converted from a copy of the source) in document
    /// order, and gives pieces the actions their source names set. usvg
    /// drops groups that do nothing, so groups are renamed only if none were
    /// dropped.
    fn apply(&self, nodes: &mut [Node]) {
        let (mut groups, mut shapes) = (0, 0);
        count(nodes, &mut groups, &mut shapes);
        if shapes != self.shapes.len() {
            return;
        }
        let rename_groups = groups == self.groups.len();
        let (mut gi, mut si) = (0, 0);
        self.rename(nodes, rename_groups, &mut gi, &mut si);
    }

    fn rename(&self, nodes: &mut [Node], rename_groups: bool, gi: &mut usize, si: &mut usize) {
        // Siblings are stored topmost first, the reverse of document order.
        for node in nodes.iter_mut().rev() {
            match node {
                Node::Group(g) => {
                    if let Some(name) = self.groups[*gi].as_ref().filter(|_| rename_groups) {
                        g.name.clone_from(name);
                    }
                    *gi += 1;
                    self.rename(&mut g.children, rename_groups, gi, si);
                }
                Node::Piece(p) => {
                    let (name, action) = &self.shapes[*si];
                    if let Some(name) = name {
                        p.name.clone_from(name);
                    }
                    if let Some(action) = action {
                        p.action = *action;
                    }
                    *si += 1;
                }
            }
        }
    }
}

/// An element's label, else its id.
fn element_name(n: roxmltree::Node<'_, '_>, labels: &HashMap<String, String>) -> Option<String> {
    n.attribute("id")
        .map(|id| labels.get(id).cloned().unwrap_or_else(|| id.to_owned()))
}

fn count(nodes: &[Node], groups: &mut usize, shapes: &mut usize) {
    for node in nodes {
        match node {
            Node::Group(g) => {
                *groups += 1;
                count(&g.children, groups, shapes);
            }
            Node::Piece(_) => *shapes += 1,
        }
    }
}

/// Decimal places kept in imported path data (0.00001 in).
const PRECISION: usize = 5;

/// Errors importing an SVG.
#[derive(Debug, Error, PartialEq)]
pub enum ImportError {
    /// The file is not valid SVG.
    #[error("invalid SVG: {0}")]
    Parse(String),
    /// The file has no paths to import.
    #[error("the SVG contains no paths")]
    Empty,
    /// An import pattern in the settings is not a valid regular expression.
    #[error("import pattern `{field}` is invalid: {message}")]
    Pattern {
        /// Which pattern, e.g. `print_front`.
        field: String,
        /// What is wrong with it.
        message: String,
    },
}

/// The result of reading an SVG: one group holding everything, plus warnings
/// about content that was skipped.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedSvg {
    /// Top-level group, named after the file.
    pub root: Group,
    /// Human-readable notes about skipped content.
    pub warnings: Vec<String>,
}

/// What [`Project::add_import`] added.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImportReport {
    /// Id of the new top-level group.
    pub group_id: String,
    /// Number of pieces imported.
    pub pieces: usize,
    /// Notes about skipped content.
    pub warnings: Vec<String>,
}

/// Reads an SVG document into a group of pieces.
///
/// `name` names the top-level group, typically the file name without its
/// extension. Linked images are resolved against the current directory; use
/// [`import_svg_in`] for a file's own directory.
///
/// # Errors
///
/// [`ImportError::Parse`] for malformed SVG, [`ImportError::Empty`] if no
/// visible paths were found.
pub fn import_svg(text: &str, name: &str) -> Result<ImportedSvg, ImportError> {
    import_svg_in(text, name, None)
}

/// Like [`import_svg`], resolving relative image links against `base_dir`
/// (normally the SVG file's directory).
///
/// Images linked to files (`xlink:href="photo.png"` or a `file:` URL) stay
/// linked: the piece's image keeps the file's absolute path rather than a
/// copy of its data. Embedded (`data:`) images are kept as data URIs.
///
/// # Errors
///
/// As [`import_svg`].
pub fn import_svg_in(
    text: &str,
    name: &str,
    base_dir: Option<&Path>,
) -> Result<ImportedSvg, ImportError> {
    import_svg_with(text, name, base_dir, default_rules(), DEFAULT_MASKED_BLEED)
}

/// Like [`import_svg_in`], reading actions, attachments and exclusions from
/// labels with `rules` (from the app's import settings).
///
/// Images the rules mark as masked prints are cut to the outline of every cut
/// piece or attachment they cover, grown by `masked_bleed` inches, and
/// attached to it.
///
/// # Errors
///
/// As [`import_svg`].
pub fn import_svg_with(
    text: &str,
    name: &str,
    base_dir: Option<&Path>,
    rules: &LabelRules,
    masked_bleed: f64,
) -> Result<ImportedSvg, ImportError> {
    let xml = roxmltree::Document::parse(text).map_err(|e| ImportError::Parse(e.to_string()))?;
    let mut options = usvg::Options {
        resources_dir: base_dir.map(Path::to_path_buf),
        ..usvg::Options::default()
    };
    // usvg reads linked files to size the images; accept `file:` URLs too.
    let read_file = usvg::ImageHrefResolver::default_string_resolver();
    options.image_href_resolver.resolve_string =
        Box::new(move |href, opts| read_file(&link_path(href, None).to_string_lossy(), opts));
    let tree =
        usvg::Tree::from_str(text, &options).map_err(|e| ImportError::Parse(e.to_string()))?;

    // A non-identity viewBox mapping puts everything in one unnamed group.
    let mut top = tree.root();
    while let [usvg::Node::Group(g)] = top.children() {
        if !g.id().is_empty() {
            break;
        }
        top = g;
    }

    let mut ctx = Context::new(&xml, base_dir, rules);
    let mut children = ctx.convert_children(top, None);
    if ctx.pieces == 0 {
        return Err(ImportError::Empty);
    }

    let unused_masks = attach_masked_prints(&mut children, &ctx.masks, masked_bleed);

    let mut warnings = Vec::new();
    if ctx.texts > 0 {
        warnings.push(format!(
            "skipped {} text element(s); convert text to paths before importing",
            ctx.texts
        ));
    }
    let mut missing: Vec<_> = ctx
        .links
        .iter()
        .filter(|(id, path)| !ctx.links_found.contains(id) && !ctx.excluded(id) && !path.is_file())
        .map(|(_, path)| path.display().to_string())
        .collect();
    if !missing.is_empty() {
        missing.sort();
        warnings.push(format!("linked image(s) not found: {}", missing.join(", ")));
    }
    if ctx.images > 0 {
        warnings.push(format!(
            "skipped {} image(s) that are SVG or could not be loaded",
            ctx.images
        ));
    }
    if !unused_masks.is_empty() {
        warnings.push(format!(
            "masked print(s) that cover no cut shape were left out: {}",
            unused_masks.join(", ")
        ));
    }
    if ctx.vector_masks > 0 {
        warnings.push(format!(
            "skipped {} vector masked print(s); only images can be masked prints",
            ctx.vector_masks
        ));
    }
    if ctx.clipped_shapes > 0 {
        warnings.push(format!(
            "{} shape(s) inside a clip were imported unclipped; only images are clipped",
            ctx.clipped_shapes
        ));
    }
    if ctx.non_color_paint > 0 {
        warnings.push(format!(
            "{} piece(s) use a gradient or pattern; they were colored black",
            ctx.non_color_paint
        ));
    }

    Ok(ImportedSvg {
        root: Group {
            id: new_id(),
            name: name.to_owned(),
            attached: false,
            canvas_transform: Transform::IDENTITY,
            children,
        },
        warnings,
    })
}

/// Compiled [`ImportRegexes`]: what an element's label (or id) says about it.
#[derive(Debug, Clone)]
pub struct LabelRules {
    /// Action patterns, most specific first.
    actions: Vec<(Action, Regex)>,
    attach: Option<Regex>,
    ignore: Option<Regex>,
    mask: Option<Regex>,
}

impl Default for LabelRules {
    fn default() -> Self {
        Self::new(&ImportRegexes::default()).expect("default import patterns compile")
    }
}

impl LabelRules {
    /// Compiles `regexes`, ignoring case. Blank patterns are left out.
    ///
    /// # Errors
    ///
    /// [`ImportError::Pattern`] naming the first pattern that doesn't compile.
    pub fn new(regexes: &ImportRegexes) -> Result<Self, ImportError> {
        let compile = |field: &str, pattern: &str| -> Result<Option<Regex>, ImportError> {
            if pattern.trim().is_empty() {
                return Ok(None);
            }
            RegexBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .map(Some)
                .map_err(|e| ImportError::Pattern {
                    field: field.to_owned(),
                    message: e.to_string(),
                })
        };
        let r = regexes;
        let mut actions = Vec::new();
        for (action, field, pattern) in [
            (Action::PrintFront, "print_front", &r.print_front),
            (Action::PrintBack, "print_back", &r.print_back),
            (Action::Score, "score", &r.score),
            (Action::Draw, "draw", &r.draw),
            (Action::Cut, "cut", &r.cut),
            (Action::Guide, "guide", &r.guide),
            (Action::Print, "print", &r.print),
        ] {
            if let Some(re) = compile(field, pattern)? {
                actions.push((action, re));
            }
        }
        Ok(Self {
            actions,
            attach: compile("attach", &r.attach)?,
            ignore: compile("ignore", &r.ignore)?,
            mask: compile("mask", &r.mask)?,
        })
    }

    /// The action a name sets, if any.
    pub fn action(&self, name: &str) -> Option<Action> {
        self.actions
            .iter()
            .find(|(_, re)| re.is_match(name))
            .map(|(a, _)| *a)
    }

    /// Whether a group name marks an attachment.
    pub fn is_attachment(&self, name: &str) -> bool {
        self.attach.as_ref().is_some_and(|re| re.is_match(name))
    }

    /// Whether a name keeps the element, and everything inside it, out of the import.
    pub fn is_ignored(&self, name: &str) -> bool {
        self.ignore.as_ref().is_some_and(|re| re.is_match(name))
    }

    /// Whether a name marks an image as a masked print.
    pub fn is_mask(&self, name: &str) -> bool {
        self.mask.as_ref().is_some_and(|re| re.is_match(name))
    }
}

fn default_rules() -> &'static LabelRules {
    static RULES: OnceLock<LabelRules> = OnceLock::new();
    RULES.get_or_init(LabelRules::default)
}

/// The action the default import patterns give a node name: names starting
/// with `score`, `draw`, `cut`, `guide` or `print`, or ending with `score`,
/// `draw`, `guide` or `print`, get that action (ignoring case). A print name
/// that also says `front` or `back` next to `print` prints on that side only.
pub fn action_from_name(name: &str) -> Option<Action> {
    default_rules().action(name)
}

/// Whether the default patterns make a group name an attachment: it starts
/// with `&`, or with `attach` (ignoring case and leading spaces).
pub fn is_attachment_name(name: &str) -> bool {
    default_rules().is_attachment(name)
}

struct Context<'r> {
    rules: &'r LabelRules,
    /// The clip of the innermost clipped group being converted, in inches.
    clip: Option<BezPath>,
    /// Shapes (not images) inside a clip, imported unclipped.
    clipped_shapes: usize,
    /// Whether a group being converted is named as a masked print.
    in_mask: bool,
    /// Masked prints found, bottom first.
    masks: Vec<MaskedPrint>,
    /// Vector prints named as masked prints, left out.
    vector_masks: usize,
    /// `inkscape:label` by element id.
    labels: HashMap<String, String>,
    /// Source names of each `<use>` element (clone), by the clone's id.
    uses: HashMap<String, CloneNames>,
    /// Absolute paths of images linked to files, by the `<image>` id.
    links: HashMap<String, PathBuf>,
    /// Ids of linked images that were imported.
    links_found: Vec<String>,
    texts: usize,
    images: usize,
    non_color_paint: usize,
    pieces: usize,
    unnamed_groups: usize,
    unnamed_paths: usize,
}

impl<'r> Context<'r> {
    fn new(xml: &roxmltree::Document<'_>, base_dir: Option<&Path>, rules: &'r LabelRules) -> Self {
        let mut labels = HashMap::new();
        let mut links = HashMap::new();
        let mut texts = 0;
        for node in xml.descendants().filter(|n| n.is_element()) {
            if let (Some(id), Some(label)) =
                (node.attribute("id"), node.attribute((INKSCAPE_NS, "label")))
            {
                labels.insert(id.to_owned(), label.to_owned());
            }
            let tag = node.tag_name();
            if tag.name() == "image" && tag.namespace() == Some(SVG_NS) {
                let href = node
                    .attribute((XLINK_NS, "href"))
                    .or_else(|| node.attribute("href"));
                if let (Some(id), Some(href)) = (node.attribute("id"), href) {
                    if !href.trim_start().starts_with("data:") {
                        links.insert(id.to_owned(), link_path(href, base_dir));
                    }
                }
            }
            if tag.name() == "text"
                && tag.namespace() == Some(SVG_NS)
                && !node.ancestors().any(|a| a.tag_name().name() == "defs")
            {
                texts += 1;
            }
        }
        let mut uses = HashMap::new();
        for node in xml
            .descendants()
            .filter(|n| n.has_tag_name((SVG_NS, "use")))
        {
            let Some(id) = node.attribute("id") else {
                continue;
            };
            let href = node
                .attribute((XLINK_NS, "href"))
                .or_else(|| node.attribute("href"))
                .and_then(|h| h.strip_prefix('#'));
            let source =
                href.and_then(|h| xml.descendants().find(|n| n.attribute("id") == Some(h)));
            let names =
                source.map_or_else(CloneNames::default, |s| CloneNames::of(s, &labels, rules));
            uses.insert(id.to_owned(), names);
        }
        Self {
            rules,
            clip: None,
            clipped_shapes: 0,
            in_mask: false,
            masks: Vec::new(),
            vector_masks: 0,
            labels,
            uses,
            links,
            links_found: Vec::new(),
            texts,
            images: 0,
            non_color_paint: 0,
            pieces: 0,
            unnamed_groups: 0,
            unnamed_paths: 0,
        }
    }

    /// Whether the element's name (label or id) matches the ignore pattern,
    /// which keeps it and everything inside it out of the import.
    fn excluded(&self, id: &str) -> bool {
        !id.is_empty()
            && self
                .rules
                .is_ignored(self.labels.get(id).map_or(id, String::as_str))
    }

    /// Label, then id, then a numbered fallback.
    fn name_for(&mut self, id: &str, is_group: bool) -> String {
        if let Some(label) = self.labels.get(id) {
            return label.clone();
        }
        if !id.is_empty() {
            return id.to_owned();
        }
        if is_group {
            self.unnamed_groups += 1;
            format!("Group {}", self.unnamed_groups)
        } else {
            self.unnamed_paths += 1;
            format!("Path {}", self.unnamed_paths)
        }
    }

    fn convert_children(&mut self, group: &usvg::Group, inherited: Option<Action>) -> Vec<Node> {
        let mut out = Vec::new();
        for child in group.children() {
            match child {
                usvg::Node::Group(g) if self.excluded(g.id()) => {}
                usvg::Node::Path(p) if self.excluded(p.id()) => {}
                usvg::Node::Image(i) if self.excluded(i.id()) => {}
                usvg::Node::Group(g) => {
                    // Images inside a clipped group are clipped to it: the
                    // clip becomes their outline.
                    let outer = g.clip_path().map(|c| self.clip.replace(clip_outline(g, c)));
                    self.convert_group(g, inherited, &mut out);
                    if let Some(outer) = outer {
                        self.clip = outer;
                    }
                }
                usvg::Node::Path(p) => {
                    if let Some(piece) = self.convert_path(p, inherited) {
                        out.push(Node::Piece(piece));
                    }
                }
                usvg::Node::Image(img) => self.convert_image(img, img.id(), inherited, &mut out),
                usvg::Node::Text(_) => self.texts += 1,
            }
        }
        // SVG paints later elements on top; the hierarchy lists the top first.
        out.reverse();
        out
    }

    /// Converts a group into `out`: folded away, as an image piece, or as a
    /// group of its converted children.
    fn convert_group(&mut self, g: &usvg::Group, inherited: Option<Action>, out: &mut Vec<Node>) {
        // usvg wraps a transformed shape in an unnamed group; fold
        // those away rather than nesting every such piece.
        if g.id().is_empty() && g.children().len() == 1 {
            out.extend(self.convert_children(g, inherited));
            return;
        }
        // usvg wraps an `<image>` in a group carrying its id.
        if let [usvg::Node::Image(img)] = g.children() {
            if img.id().is_empty() {
                self.convert_image(img, g.id(), inherited, out);
                return;
            }
        }
        let name = self.name_for(g.id(), true);
        // A clone takes its own name's action, then its source's,
        // then its layer's.
        let source_action = self.uses.get(g.id()).and_then(|c| c.action);
        let action = self.rules.action(&name).or(source_action).or(inherited);
        let masked = self.rules.is_mask(&name) || self.uses.get(g.id()).is_some_and(|c| c.mask);
        let outer_mask = self.in_mask;
        self.in_mask |= masked;
        let mut children = self.convert_children(g, action);
        self.in_mask = outer_mask;
        // usvg turns a `<use>` (an Inkscape clone) into a group
        // around a copy of its source; a clone of a single path
        // or group is just a copy of it, named after the clone.
        if let Some(names) = self.uses.get(g.id()) {
            names.apply(&mut children);
            match children.as_mut_slice() {
                [Node::Piece(piece)] => {
                    piece.name = name.clone();
                    if let Some(a) = self.rules.action(&name) {
                        piece.action = a;
                    }
                }
                [Node::Group(inner)] => {
                    inner.attached |= self.rules.is_attachment(&name);
                    inner.name = name.clone();
                }
                _ => {}
            }
            if children.len() == 1 {
                out.append(&mut children);
                return;
            }
        }
        if !children.is_empty() {
            out.push(Node::Group(Group {
                id: new_id(),
                attached: self.rules.is_attachment(&name),
                name,
                canvas_transform: Transform::IDENTITY,
                children,
            }));
        }
    }

    fn convert_path(&mut self, path: &usvg::Path, inherited: Option<Action>) -> Option<Piece> {
        if !path.is_visible() {
            return None;
        }
        let to_inches = Affine::scale(1.0 / PX_PER_INCH) * affine(path.abs_transform());
        let mut bez = to_bez(path.data());
        bez.apply_affine(to_inches);
        if bez.elements().len() < 2 {
            return None;
        }
        let name = self.name_for(path.id(), false);
        let action = self.rules.action(&name).or(inherited).unwrap_or_default();
        if action.is_print() && (self.in_mask || self.rules.is_mask(&name)) {
            self.vector_masks += 1;
            return None;
        }
        if self.clip.is_some() {
            self.clipped_shapes += 1;
        }
        let bounds = bez.bounding_box();
        bez.apply_affine(Affine::translate((-bounds.x0, -bounds.y0)));

        // One color per piece: the fill when there is one, else the
        // outline; a fully transparent paint counts as none.
        let fill = path
            .fill()
            .filter(|f| f.opacity().get() > 0.0)
            .map(usvg::Fill::paint);
        let stroke = path
            .stroke()
            .filter(|s| s.opacity().get() > 0.0)
            .map(usvg::Stroke::paint);
        let filled = fill.is_some();
        let solid = |paint: Option<&usvg::Paint>| match paint {
            Some(usvg::Paint::Color(c)) => Some(Color::rgb(c.red, c.green, c.blue)),
            _ => None,
        };
        // A gradient or pattern fill takes the outline's color, if solid.
        let color = match solid(fill).or_else(|| solid(stroke)) {
            Some(color) => color,
            None if fill.or(stroke).is_some() => {
                self.non_color_paint += 1;
                Color::BLACK
            }
            // Neither shows: a transparent fill, and no outline.
            None => Color::WHITE,
        };

        self.pieces += 1;
        Some(Piece {
            id: new_id(),
            name,
            path: path_data(&bez),
            color,
            filled,
            action,
            canvas_transform: Transform::translate(round(bounds.x0), round(bounds.y0)),
            image: None,
        })
    }
}

impl Context<'_> {
    /// Converts an image into a print piece in `out`, or sets it aside as a
    /// masked print.
    fn convert_image(
        &mut self,
        image: &usvg::Image,
        id: &str,
        inherited: Option<Action>,
        out: &mut Vec<Node>,
    ) {
        let Some((picture, mut outline)) = self.read_image(image, id) else {
            self.images += 1;
            return;
        };
        let name = self.name_for(id, false);
        // An image always prints; its name can pick the side.
        let own = self.rules.action(&name).filter(|a| a.is_print());
        let source = self.uses.get(id);
        if self.in_mask || self.rules.is_mask(&name) || source.is_some_and(|c| c.mask) {
            let action = own
                .or(source.and_then(|c| c.action).filter(|a| a.is_print()))
                .or(inherited.filter(|a| a.is_print()))
                .unwrap_or(Action::Print);
            self.masks.push(MaskedPrint {
                name,
                action,
                image: picture,
                outline,
            });
            return;
        }
        let bounds = outline.bounding_box();
        let to_local = Affine::translate((-bounds.x0, -bounds.y0));
        outline.apply_affine(to_local);
        self.pieces += 1;
        out.push(Node::Piece(Piece {
            id: new_id(),
            name,
            path: path_data(&outline),
            color: Color::BLACK,
            filled: false,
            action: own.unwrap_or(Action::Print),
            canvas_transform: Transform::translate(round(bounds.x0), round(bounds.y0)),
            image: Some(PieceImage {
                matrix: (to_local * Affine::new(picture.matrix)).as_coeffs(),
                ..picture
            }),
        }));
    }

    /// An image's picture (linked, or as a data URI) and its outline: the
    /// transformed image box, or the clip it is inside. Both in canvas
    /// coordinates.
    fn read_image(&mut self, image: &usvg::Image, id: &str) -> Option<(PieceImage, BezPath)> {
        if !image.is_visible() {
            return None;
        }
        let href = if let Some(path) = self.links.get(id) {
            // Linked: keep the link (any format the webview can show).
            self.links_found.push(id.to_owned());
            path.to_string_lossy().into_owned()
        } else {
            let (mime, data) = match image.kind() {
                usvg::ImageKind::PNG(d) => ("image/png", d),
                usvg::ImageKind::JPEG(d) => ("image/jpeg", d),
                usvg::ImageKind::GIF(d) => ("image/gif", d),
                usvg::ImageKind::WEBP(d) => ("image/webp", d),
                usvg::ImageKind::SVG(_) => return None,
            };
            format!("data:{mime};base64,{}", BASE64.encode(data.as_slice()))
        };
        let size = image.size();
        let (w, h) = (f64::from(size.width()), f64::from(size.height()));
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let to_inches = Affine::scale(1.0 / PX_PER_INCH) * affine(image.abs_transform());
        let outline = match &self.clip {
            Some(clip) => clip.clone(),
            None => {
                let mut b = kurbo::Rect::new(0.0, 0.0, w, h).to_path(0.1);
                b.apply_affine(to_inches);
                b
            }
        };
        let picture = PieceImage {
            href,
            width: w,
            height: h,
            matrix: to_inches.as_coeffs(),
        };
        Some((picture, outline))
    }
}

/// The file an image link points at: `file:` URLs and `%XX` escapes are
/// decoded, and relative paths are joined to `base_dir`.
fn link_path(href: &str, base_dir: Option<&Path>) -> PathBuf {
    let href = href.trim();
    let raw = match href.strip_prefix("file://") {
        // `file:///C:/x` is `C:/x` on Windows; `file:///home/x` is `/home/x`.
        Some(rest) => {
            let drive = rest.len() > 2 && rest.as_bytes()[2] == b':';
            if drive && rest.starts_with('/') {
                &rest[1..]
            } else {
                rest
            }
        }
        None => href.strip_prefix("file:").unwrap_or(href),
    };
    let path = PathBuf::from(percent_decode(raw));
    match base_dir {
        Some(dir) if path.is_relative() => dir.join(path),
        _ => path,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A clipped group's clip as one path in inches: every shape in the clip
/// path, in the group's coordinates.
fn clip_outline(g: &usvg::Group, clip: &usvg::ClipPath) -> BezPath {
    fn collect(group: &usvg::Group, to: Affine, out: &mut BezPath) {
        for node in group.children() {
            match node {
                usvg::Node::Path(p) => {
                    let mut bez = to_bez(p.data());
                    bez.apply_affine(to * affine(p.abs_transform()));
                    out.extend(bez);
                }
                usvg::Node::Group(inner) => collect(inner, to, out),
                _ => {}
            }
        }
    }
    let to =
        Affine::scale(1.0 / PX_PER_INCH) * affine(g.abs_transform()) * affine(clip.transform());
    let mut out = BezPath::new();
    collect(clip.root(), to, &mut out);
    out
}

fn affine(t: usvg::Transform) -> Affine {
    Affine::new([
        f64::from(t.sx),
        f64::from(t.ky),
        f64::from(t.kx),
        f64::from(t.sy),
        f64::from(t.tx),
        f64::from(t.ty),
    ])
}

fn to_bez(path: &usvg::tiny_skia_path::Path) -> BezPath {
    let pt = |p: usvg::tiny_skia_path::Point| kurbo::Point::new(f64::from(p.x), f64::from(p.y));
    let mut bez = BezPath::new();
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => bez.move_to(pt(p)),
            PathSegment::LineTo(p) => bez.line_to(pt(p)),
            PathSegment::QuadTo(c, p) => bez.quad_to(pt(c), pt(p)),
            PathSegment::CubicTo(c1, c2, p) => bez.curve_to(pt(c1), pt(c2), pt(p)),
            PathSegment::Close => bez.close_path(),
        }
    }
    bez
}

pub(crate) fn round(v: f64) -> f64 {
    let scale = 10f64.powi(PRECISION as i32);
    let r = (v * scale).round() / scale;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn num(out: &mut String, v: f64) {
    let s = format!("{:.*}", PRECISION, round(v));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    out.push_str(if s == "-0" { "0" } else { s });
}

/// Compact SVG path data with absolute commands.
pub(crate) fn path_data(bez: &BezPath) -> String {
    let mut out = String::new();
    let point = |out: &mut String, p: kurbo::Point| {
        num(out, p.x);
        out.push(' ');
        num(out, p.y);
    };
    for el in bez.elements() {
        if !out.is_empty() {
            out.push(' ');
        }
        match *el {
            PathEl::MoveTo(p) => {
                out.push('M');
                point(&mut out, p);
            }
            PathEl::LineTo(p) => {
                out.push('L');
                point(&mut out, p);
            }
            PathEl::QuadTo(c, p) => {
                out.push('Q');
                point(&mut out, c);
                out.push(' ');
                point(&mut out, p);
            }
            PathEl::CurveTo(c1, c2, p) => {
                out.push('C');
                point(&mut out, c1);
                out.push(' ');
                point(&mut out, c2);
                out.push(' ');
                point(&mut out, p);
            }
            PathEl::ClosePath => out.push('Z'),
        }
    }
    out
}

impl Project {
    /// Adds an imported SVG as a new top-level group. The pieces are not
    /// placed on any mat; layouts are arranged separately (e.g. with the
    /// frontend's Auto Place).
    pub fn add_import(&mut self, imported: ImportedSvg) -> ImportReport {
        let root = Node::Group(imported.root);
        let report = ImportReport {
            group_id: root.id().to_owned(),
            pieces: root.pieces().len(),
            warnings: imported.warnings,
        };
        self.nodes.push(root);
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_prefixes() {
        assert_eq!(action_from_name("Score fold 1"), Some(Action::Score));
        assert_eq!(action_from_name("  CUT outline"), Some(Action::Cut));
        assert_eq!(action_from_name("guide-grid"), Some(Action::Guide));
        assert_eq!(action_from_name("outline"), None);
        assert_eq!(action_from_name("scissors"), None);
    }

    #[test]
    fn action_suffixes() {
        assert_eq!(action_from_name("Lid score"), Some(Action::Score));
        assert_eq!(action_from_name("Title DRAW"), Some(Action::Draw));
        assert_eq!(action_from_name("draw-outline"), Some(Action::Draw));
        assert_eq!(action_from_name("photo-print "), Some(Action::Print));
        assert_eq!(action_from_name("Center GUIDE"), Some(Action::Guide));
        // `cut` only counts as a prefix.
        assert_eq!(action_from_name("shortcut"), None);
        assert_eq!(action_from_name("Print back"), Some(Action::PrintBack));
        assert_eq!(
            action_from_name("logo front print"),
            Some(Action::PrintFront)
        );
        assert_eq!(
            action_from_name("sticker1 print front"),
            Some(Action::PrintFront)
        );
        assert_eq!(action_from_name("Logo Print-Back"), Some(Action::PrintBack));
        assert_eq!(action_from_name("lid back"), None);
    }

    #[test]
    fn custom_label_rules() {
        let regexes = ImportRegexes {
            score: "^fold".into(),
            ignore: "  ".into(),
            ..ImportRegexes::default()
        };
        let rules = LabelRules::new(&regexes).unwrap();
        assert_eq!(rules.action("Fold 1"), Some(Action::Score));
        assert_eq!(rules.action("lid score"), None);
        assert!(!rules.is_ignored("#hidden"), "blank pattern is off");
        let bad = ImportRegexes {
            cut: "(".into(),
            ..ImportRegexes::default()
        };
        assert!(
            matches!(LabelRules::new(&bad), Err(ImportError::Pattern { field, .. }) if field == "cut")
        );
    }

    #[test]
    fn attachment_names() {
        assert!(is_attachment_name("&Card"));
        assert!(is_attachment_name("  Attach lid"));
        assert!(!is_attachment_name("Card &"));
    }

    #[test]
    fn path_data_is_compact() {
        let mut bez = BezPath::new();
        bez.move_to((0.0, -0.000001));
        bez.line_to((1.5, 2.0));
        bez.quad_to((1.0, 1.0), (0.333333333, 0.25));
        bez.curve_to((1.0, 1.0), (2.0, 2.0), (3.0, 3.0));
        bez.close_path();
        assert_eq!(
            path_data(&bez),
            "M0 0 L1.5 2 Q1 1 0.33333 0.25 C1 1 2 2 3 3 Z"
        );
        // And it parses back.
        assert!(BezPath::from_svg(&path_data(&bez)).is_ok());
    }
}
