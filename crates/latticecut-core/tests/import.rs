//! SVG import against fixture files.

use kurbo::{BezPath, Rect, Shape};
use latticecut_core::project::{Action, Group, Node, Piece, Project};
use latticecut_core::{import_svg, Color, ImportError, Transform};

fn fixture(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

fn group(node: &Node) -> &Group {
    match node {
        Node::Group(g) => g,
        Node::Piece(p) => panic!("expected a group, got piece {:?}", p.name),
    }
}

fn piece(node: &Node) -> &Piece {
    node.as_piece()
        .unwrap_or_else(|| panic!("expected a piece, got {:?}", node.name()))
}

/// Bounds of the piece's path in its own coordinates.
fn local_bounds(p: &Piece) -> Rect {
    BezPath::from_svg(&p.path).unwrap().bounding_box()
}

fn assert_close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-4, "{a} != {b}");
}

/// Asserts the piece sits at (x, y) on the canvas with the given size.
fn assert_placed(p: &Piece, x: f64, y: f64, w: f64, h: f64) {
    let t = p.canvas_transform;
    assert_eq!((t.rotation, t.scale_x, t.scale_y), (0.0, 1.0, 1.0));
    assert_close(t.x, x);
    assert_close(t.y, y);
    let b = local_bounds(p);
    assert_close(b.x0, 0.0);
    assert_close(b.y0, 0.0);
    assert_close(b.width(), w);
    assert_close(b.height(), h);
}

#[test]
fn inkscape_layers_labels_and_actions() {
    let imported = import_svg(&fixture("inkscape_box.svg"), "inkscape_box").unwrap();
    let root = &imported.root;
    assert_eq!(root.name, "inkscape_box");
    assert_eq!(root.canvas_transform, Transform::IDENTITY);

    let names: Vec<_> = root.children.iter().map(Node::name).collect();
    assert_eq!(
        names,
        ["Guides", "Score lines", "Cut layer"],
        "topmost first"
    );

    let cut = group(&root.children[2]);
    let outline = piece(&cut.children[1]);
    assert_eq!(outline.name, "Box outline");
    assert_eq!(outline.action, Action::Cut);
    assert_eq!(outline.color, Color::rgb(255, 0, 0));
    assert_placed(outline, 1.0, 1.0, 2.0, 1.0);

    let circle = piece(&cut.children[0]);
    assert_eq!(circle.name, "circle1", "falls back to the element id");
    assert_eq!(
        circle.color,
        Color::rgb(0, 0, 255),
        "fill used without stroke"
    );
    assert_placed(circle, 3.5, 1.0, 1.0, 1.0);

    // The layer's translate(96, 0) is baked into the pieces.
    let score = group(&root.children[1]);
    let fold = piece(&score.children[1]);
    assert_eq!(fold.action, Action::Score, "inherited from the layer name");
    assert_placed(fold, 1.0, 1.0, 2.0, 0.0);
    let tab = piece(&score.children[0]);
    assert_eq!((tab.name.as_str(), tab.action), ("cut tab", Action::Cut));
    assert_eq!(tab.color, Color::rgb(0, 255, 0));
    assert_placed(tab, 1.0, 2.0, 1.0, 0.0);

    let guides = group(&root.children[0]);
    let guide = piece(&guides.children[0]);
    assert_eq!(guide.action, Action::Guide);
    assert_placed(guide, 0.0, 5.0, 6.0, 0.0);

    assert_eq!(imported.warnings.len(), 1, "{:?}", imported.warnings);
    assert!(imported.warnings[0].contains("text"));
}

#[test]
fn millimetre_document_and_unnamed_nodes() {
    let imported = import_svg(&fixture("mm_units.svg"), "mm").unwrap();
    let root = &imported.root;
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(root.children.len(), 2);

    let rect = piece(&root.children[1]);
    assert_eq!(rect.name, "Path 1");
    assert_eq!(rect.color, Color::rgb(0x12, 0x34, 0x56));
    assert_placed(rect, 1.0, 0.0, 1.0, 0.5);

    let g = group(&root.children[0]);
    assert_eq!(g.name, "Group 1");
    assert_eq!(g.children.len(), 2, "transformed rect is not wrapped");
    // scale(2) on a 0.5 in square at (0, 1 in) -> 1 in square at (0, 2 in).
    assert_placed(piece(&g.children[1]), 0.0, 2.0, 1.0, 1.0);

    let curve = piece(&g.children[0]);
    assert!(
        curve.path.contains('C'),
        "curves stay curves: {}",
        curve.path
    );
    assert_eq!(curve.color, Color::rgb(0xab, 0xcd, 0xef));
    let b = local_bounds(curve);
    assert_close(b.width(), 0.5);
    assert_close(b.height(), 0.375);
}

#[test]
fn rejects_bad_input() {
    assert!(matches!(
        import_svg("<svg", "x"),
        Err(ImportError::Parse(_))
    ));
    let empty = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;
    assert_eq!(import_svg(empty, "x"), Err(ImportError::Empty));
}

#[test]
fn import_adds_a_group_and_leaves_layouts_alone() {
    let mut project = Project::new();
    let before = project.layouts.clone();
    let imported = import_svg(&fixture("inkscape_box.svg"), "box").unwrap();
    let report = project.add_import(imported);
    project.validate().unwrap();

    assert_eq!(report.pieces, 5);
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(project.nodes[0].id(), report.group_id);
    assert_eq!(project.layouts, before, "no mats or instances are created");
    assert_eq!(
        project.layouts[0].mats.len(),
        1,
        "a new layout starts with one mat"
    );
    assert!(project.layouts[0].mats[0].color.is_none());

    // Round-trips through the file format.
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
}

#[test]
fn attach_groups_are_placed_whole() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="4in" viewBox="0 0 384 384">
      <g id="g1" inkscape:label="Attach card">
        <path id="guide-frame" d="M96 96 H288" stroke="#888888"/>
        <path id="outline" d="M96 192 H288 V288 H96 Z" stroke="#ff0000"/>
        <path id="fold" inkscape:label="score fold" d="M192 192 V288" stroke="#00ff00"/>
      </g>
      <path id="loose" d="M0 0 H96" stroke="#00ff00"/>
    </svg>"##;
    let mut project = Project::new();
    let report = project.add_import(import_svg(svg, "card").unwrap());
    assert_eq!(report.pieces, 4);

    let card = group(&group(&project.nodes[0]).children[1]).clone();
    assert!(card.attached);
    let units: Vec<_> = project
        .layout_units()
        .into_iter()
        .map(|n| n.name().to_owned())
        .collect();
    assert_eq!(units, ["loose", "Attach card"]);

    // Placed at the canvas position of its top-left, the attachment keeps
    // its pieces' arrangement on the mat.
    let canvas = project.canvas_transforms();
    let origin = project
        .unit_origin(project.node(&card.id).unwrap(), &canvas)
        .unwrap();
    assert_eq!((origin.x, origin.y), (1.0, 1.0));
    let layout = &mut project.layouts[0];
    let mat_id = layout.mats[0].id.clone();
    layout.instances.push(latticecut_core::Instance::new(
        card.id.clone(),
        mat_id.clone(),
        1.0,
        1.0,
    ));
    project.validate().unwrap();
    let placed = project.mat_pieces(
        &project.layouts[0],
        &mat_id,
        latticecut_core::CutSettings::default().paper_size,
    );
    assert_eq!(placed.len(), 3);
}

#[test]
fn one_color_per_piece() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="5in" height="1in" viewBox="0 0 480 96">
      <path id="both" d="M0 0 H96 V96 H0 Z" fill="#0000ff" stroke="#ff0000"/>
      <path id="fill" d="M96 0 H192 V96 H96 Z" fill="#00ffff" stroke="none"/>
      <path id="outline" d="M192 0 H288 V96 H192 Z" fill="none" stroke="#00ff00"/>
      <path id="clear" d="M288 0 H384 V96 H288 Z" fill="#ff00ff" fill-opacity="0" stroke="none"/>
      <path id="gradient" d="M384 0 H480 V96 H384 Z" fill="url(#g)" stroke="#ffff00"/>
      <linearGradient id="g"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient>
    </svg>"##;
    let imported = import_svg(svg, "colors").unwrap();
    let pieces: Vec<_> = imported.root.children.iter().rev().map(piece).collect();
    let colors: Vec<_> = pieces
        .iter()
        .map(|p| (p.name.as_str(), p.color, p.filled))
        .collect();
    assert_eq!(
        colors,
        [
            ("both", Color::rgb(0, 0, 255), true),
            ("fill", Color::rgb(0, 255, 255), true),
            ("outline", Color::rgb(0, 255, 0), false),
            ("clear", Color::WHITE, false),
            ("gradient", Color::rgb(255, 255, 0), true),
        ]
    );
}

#[test]
fn clones_of_a_path_are_plain_pieces() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        width="4in" height="2in" viewBox="0 0 384 192">
      <path id="star" d="M0 0 H96 V96 H0 Z" stroke="#ff0000" fill="none"/>
      <use id="use1" xlink:href="#star" transform="translate(192 0)"/>
      <g id="pair"><path id="top" d="M0 0 H10"/><path id="bottom" d="M0 10 H10"/></g>
      <use id="use2" xlink:href="#pair" transform="translate(0 96)"/>
    </svg>"##;
    let imported = import_svg(svg, "clones").unwrap();
    let kids = &imported.root.children;
    let names: Vec<_> = kids.iter().map(|n| n.name().to_owned()).collect();
    assert_eq!(names, ["use2", "pair", "use1", "star"]);
    let clone = piece(&kids[2]);
    assert_eq!(clone.color, Color::rgb(255, 0, 0));
    assert_placed(clone, 2.0, 0.0, 1.0, 1.0);
    // A clone of a group stays a group, its pieces named like the originals.
    let copy = group(&kids[0]);
    let names: Vec<_> = copy.children.iter().map(|n| n.name().to_owned()).collect();
    assert_eq!(names, ["bottom", "top"]);
}

#[test]
fn score_layer_marks_its_pieces_and_clones() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="2in" viewBox="0 0 384 192">
      <path id="src" d="M0 0 H96" stroke="#000000"/>
      <g id="layer2" inkscape:groupmode="layer" inkscape:label="SCORE">
        <path id="line" d="M0 96 H96" stroke="#000000"/>
        <use id="use9" xlink:href="#src" transform="translate(0 48)"/>
      </g>
    </svg>"##;
    let imported = import_svg(svg, "score").unwrap();
    let layer = group(&imported.root.children[0]);
    assert_eq!(layer.name, "SCORE");
    for node in &layer.children {
        assert_eq!(piece(node).action, Action::Score, "{}", node.name());
    }
}

#[test]
fn clones_take_their_sources_action() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="2in" viewBox="0 0 384 192">
      <g id="layer1" inkscape:groupmode="layer" inkscape:label="Score">
        <path id="fold" d="M0 0 H96" stroke="#000000"/>
      </g>
      <g id="layer2" inkscape:groupmode="layer" inkscape:label="Layout">
        <use id="use1" xlink:href="#fold" transform="translate(0 48)"/>
      </g>
    </svg>"##;
    let imported = import_svg(svg, "clones").unwrap();
    let layout = group(&imported.root.children[0]);
    assert_eq!(layout.name, "Layout");
    assert_eq!(piece(&layout.children[0]).action, Action::Score);
}

/// A 1x1 transparent PNG.
const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

#[test]
fn images_become_print_pieces() {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        width="4in" height="4in" viewBox="0 0 384 384">
      <image id="photo" x="96" y="192" width="192" height="96"
        preserveAspectRatio="none" xlink:href="data:image/png;base64,{PNG_1X1}"/>
    </svg>"##
    );
    let imported = import_svg(&svg, "img").unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    let p = piece(&imported.root.children[0]);
    assert_eq!(p.name, "photo");
    assert_eq!(p.action, Action::Print);
    assert_placed(p, 1.0, 2.0, 2.0, 1.0);
    let image = p.image.as_ref().unwrap();
    assert!(image.href.starts_with("data:image/png;base64,"));
}

#[test]
fn clipped_images_take_the_clip_as_their_outline() {
    // As Inkscape writes it: the clip is in the image's own coordinates,
    // under its transform. The image covers 0..2 in; the circle has its
    // center at 1 in and a radius of 0.5 in.
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        width="4in" height="4in" viewBox="0 0 384 384">
      <defs><clipPath clipPathUnits="userSpaceOnUse" id="clip"><circle cx="96" cy="96" r="24"/></clipPath></defs>
      <image id="face" x="48" y="48" width="96" height="96" preserveAspectRatio="none"
        transform="matrix(2,0,0,2,-96,-96)" clip-path="url(#clip)"
        xlink:href="data:image/png;base64,{PNG_1X1}"/>
      <path id="clippedLine" d="M0 300 H96" stroke="#000000" clip-path="url(#clip)"/>
    </svg>"##
    );
    let imported = import_svg(&svg, "clip").unwrap();
    let face = imported
        .root
        .children
        .iter()
        .map(piece)
        .find(|p| p.name == "face")
        .expect("the image is imported");
    // The outline (and so the bounds) is the circle, not the image box.
    assert_placed(face, 0.5, 0.5, 1.0, 1.0);
    // The picture still spans 0..2 in, relative to the circle's corner.
    let m = face.image.as_ref().unwrap().matrix;
    let at = |x: f64, y: f64| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    let (x0, y0) = at(0.0, 0.0);
    let (x1, y1) = at(1.0, 1.0);
    assert_close(x0, -0.5);
    assert_close(y0, -0.5);
    assert_close(x1, 1.5);
    assert_close(y1, 1.5);
    assert!(
        imported
            .warnings
            .iter()
            .any(|w| w.contains("1 shape(s) inside a clip")),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn hidden_parts_are_skipped() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="2in" viewBox="0 0 384 192">
      <g id="hiddenLayer" inkscape:groupmode="layer" inkscape:label="Hidden" style="display:none">
        <path id="src" d="M0 0 H96" stroke="#000000"/>
      </g>
      <g id="shown" inkscape:groupmode="layer" inkscape:label="Shown">
        <path id="visible" d="M0 96 H96" stroke="#000000"/>
        <path id="gone" d="M0 48 H96" stroke="#000000" visibility="hidden"/>
        <path id="none" d="M0 24 H96" stroke="#000000" display="none"/>
        <g id="hiddenGroup" style="visibility:hidden"><path id="inner" d="M0 12 H96" stroke="#000000"/></g>
        <use id="clone" xlink:href="#src" transform="translate(0 48)"/>
      </g>
    </svg>"##;
    let imported = import_svg(svg, "hidden").unwrap();
    let names: Vec<String> = imported
        .root
        .children
        .iter()
        .flat_map(|n| match n {
            Node::Group(g) => g
                .children
                .iter()
                .map(|c| format!("{}/{}", g.name, c.name()))
                .collect(),
            Node::Piece(p) => vec![p.name.clone()],
        })
        .collect();
    assert_eq!(names, ["Shown/clone", "Shown/visible"]);
}

#[test]
fn hash_names_are_left_out() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="2in" viewBox="0 0 384 192">
      <g id="refs" inkscape:label="#originals">
        <path id="src" d="M0 0 H96" stroke="#000000"/>
      </g>
      <path id="keep" d="M0 96 H96" stroke="#000000"/>
      <path id="skip" inkscape:label="# note" d="M0 48 H96" stroke="#000000"/>
      <use id="clone" xlink:href="#src" transform="translate(0 24)"/>
    </svg>"##;
    let imported = import_svg(svg, "hash").unwrap();
    let names: Vec<_> = imported.root.children.iter().map(Node::name).collect();
    // Clones of excluded originals still import.
    assert_eq!(names, ["clone", "keep"]);
}

#[test]
fn linked_images_stay_linked() {
    use base64::Engine;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("pics")).unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(PNG_1X1)
        .unwrap();
    let photo = dir.path().join("pics").join("my photo.png");
    std::fs::write(&photo, png).unwrap();
    let slashed = photo.to_string_lossy().replace('\\', "/");
    let url = format!("file:///{}", slashed.trim_start_matches('/'));

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        width="4in" height="2in" viewBox="0 0 384 192">
      <image id="relative" x="0" y="0" width="96" height="96" xlink:href="pics/my%20photo.png"/>
      <image id="url" x="192" y="0" width="96" height="96" xlink:href="{url}"/>
      <image id="missing" x="0" y="96" width="96" height="96" xlink:href="nowhere.png"/>
    </svg>"##
    );
    let imported = latticecut_core::import_svg_in(&svg, "links", Some(dir.path())).unwrap();
    let hrefs: Vec<_> = imported
        .root
        .children
        .iter()
        .map(|n| std::path::PathBuf::from(&piece(n).image.as_ref().unwrap().href))
        .collect();
    // Topmost first; the missing file is skipped with a warning.
    assert_eq!(hrefs.len(), 2);
    for href in hrefs {
        assert_eq!(
            std::fs::canonicalize(href).unwrap(),
            std::fs::canonicalize(&photo).unwrap()
        );
    }
    assert_eq!(imported.warnings.len(), 1, "{:?}", imported.warnings);
}

#[test]
fn clones_of_a_group_keep_their_pieces_actions() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="2in" viewBox="0 0 384 192">
      <g id="box" inkscape:label="box">
        <path id="fold" inkscape:label="score" d="M0 0 H96" stroke="#000000"/>
        <path id="edge" d="M0 10 H96" stroke="#000000"/>
        <g id="marks" inkscape:label="guides">
          <path id="mark" d="M0 20 H96" stroke="#000000"/>
        </g>
      </g>
      <use id="use1" inkscape:label="clone" xlink:href="#box" transform="translate(0 96)"/>
    </svg>"##;
    let imported = import_svg(svg, "clones").unwrap();
    let clone = group(&imported.root.children[0]);
    assert_eq!(clone.name, "clone");
    let actions: Vec<_> = clone
        .children
        .iter()
        .map(|n| (n.name().to_owned(), n))
        .collect();
    let by_name = |name: &str| actions.iter().find(|(n, _)| n == name).unwrap().1;
    assert_eq!(piece(by_name("score")).action, Action::Score);
    assert_eq!(piece(by_name("edge")).action, Action::Cut);
    // usvg drops the copy of the plain `guides` group; its action stays.
    assert_eq!(piece(by_name("mark")).action, Action::Guide);
}

#[test]
fn image_names_pick_the_print_side() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="2in" height="1in" viewBox="0 0 192 96">
      <image id="a" inkscape:label="sticker print back" width="96" height="96"
        href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="/>
    </svg>"##;
    let imported = import_svg(svg, "images").unwrap();
    assert_eq!(piece(&imported.root.children[0]).action, Action::PrintBack);
}

/// An SVG 4 in square (96 units per inch) holding `body`.
fn svg_4in(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
        width="4in" height="4in" viewBox="0 0 384 384">{body}</svg>"##
    )
}

/// An embedded image with `attrs` (label, box, ...).
fn embedded(attrs: &str) -> String {
    format!(
        r##"<image {attrs} preserveAspectRatio="none" xlink:href="data:image/png;base64,{PNG_1X1}"/>"##
    )
}

/// A cut square 1 in wide at (`x`, `y`) units.
fn square(id: &str, x: u32, y: u32) -> String {
    format!(r##"<path id="{id}" d="M{x} {y} h96 v96 h-96 Z" stroke="#ff0000" fill="none"/>"##)
}

fn names(nodes: &[Node]) -> Vec<&str> {
    nodes.iter().map(Node::name).collect()
}

/// The canvas position of the picture's corners.
fn picture_corners(p: &Piece) -> [(f64, f64); 2] {
    let im = p.image.as_ref().unwrap();
    let m = p.canvas_transform.affine() * kurbo::Affine::new(im.matrix);
    let (a, b) = (
        m * kurbo::Point::ORIGIN,
        m * kurbo::Point::new(im.width, im.height),
    );
    [(a.x, a.y), (b.x, b.y)]
}

const WHOLE: &str = r#"width="384" height="384""#;

#[test]
fn masked_prints_attach_to_loose_cut_pieces() {
    let svg = svg_4in(&format!(
        r##"{}<g id="plain">{}{}<path id="fold" inkscape:label="score" d="M0 0 H9" stroke="#000000"/></g>"##,
        embedded(&format!(r#"id="art" inkscape:label="Art Mask" {WHOLE}"#)),
        square("a", 96, 96),
        square("b", 0, 240),
    ));
    let imported = import_svg(&svg, "mask").unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(names(&imported.root.children), ["plain"], "no mask piece");
    let plain = group(&imported.root.children[0]);
    assert!(!plain.attached);
    assert_eq!(names(&plain.children), ["score", "b", "a"]);

    let a = group(&plain.children[2]);
    assert!(a.attached);
    assert_eq!(names(&a.children), ["a", "Art Mask"]);
    assert_eq!(piece(&a.children[0]).action, Action::Cut);
    assert_placed(piece(&a.children[0]), 1.0, 1.0, 1.0, 1.0);
    let print = piece(&a.children[1]);
    assert_eq!(print.action, Action::Print);
    assert_placed(print, 0.875, 0.875, 1.25, 1.25);
    // The picture stays where it was drawn.
    let [(x0, y0), (x1, y1)] = picture_corners(print);
    for (v, want) in [(x0, 0.0), (y0, 0.0), (x1, 4.0), (y1, 4.0)] {
        assert_close(v, want);
    }

    // Art stops where the picture does.
    let b = group(&plain.children[1]);
    assert_placed(piece(&b.children[1]), 0.0, 2.375, 1.125, 1.25);

    let mut project = Project::new();
    assert_eq!(project.add_import(imported).pieces, 5);
    project.validate().unwrap();
    assert_eq!(project.layout_units().len(), 3);
}

#[test]
fn masked_prints_join_the_topmost_attachment() {
    // Two overlapping squares, one in a nested attachment: one outline.
    let svg = svg_4in(&format!(
        r##"<g id="card" inkscape:label="Attach card">{}<g id="in" inkscape:label="&amp;inner">{}</g>
        <path id="fold" inkscape:label="score" d="M0 0 H300" stroke="#000000"/></g>{}"##,
        square("a", 96, 96),
        square("b", 144, 96),
        embedded(&format!(r#"id="mask" {WHOLE}"#)),
    ));
    let imported = import_svg(&svg, "mask").unwrap();
    let card = group(&imported.root.children[0]);
    assert_eq!(names(&card.children), ["score", "&inner", "a", "mask"]);
    assert_eq!(group(&card.children[1]).children.len(), 1);
    let print = piece(&card.children[3]);
    assert_placed(print, 0.875, 0.875, 1.75, 1.25);
    assert_eq!(print.path.matches('M').count(), 1, "one merged outline");
}

#[test]
fn each_masked_print_keeps_its_side() {
    // `low` is under `high`; only `low` reaches square b.
    let svg = svg_4in(&format!(
        r##"{}<g id="l" inkscape:label="mask print back">{}</g>{}{}{}"##,
        embedded(&format!(
            r#"id="low" inkscape:label="low mask print front" {WHOLE}"#
        )),
        embedded(r#"id="high" width="240" height="240""#),
        embedded(r#"id="far" inkscape:label="far mask" x="340" y="0" width="20" height="20""#),
        square("a", 96, 96),
        square("b", 264, 264),
    ));
    let imported = import_svg(&svg, "mask").unwrap();
    assert_eq!(names(&imported.root.children), ["b", "a"]);
    let b = group(&imported.root.children[0]);
    assert_eq!(names(&b.children), ["b", "low mask print front"]);
    let a = group(&imported.root.children[1]);
    assert_eq!(names(&a.children), ["a", "high", "low mask print front"]);
    assert_eq!(piece(&a.children[1]).action, Action::PrintBack);
    assert_eq!(piece(&a.children[2]).action, Action::PrintFront);
    assert_eq!(imported.warnings.len(), 1, "{:?}", imported.warnings);
    assert!(imported.warnings[0].contains("far mask"));
}

#[test]
fn clones_and_clips_of_masked_prints() {
    let svg = svg_4in(&format!(
        r##"<defs><clipPath clipPathUnits="userSpaceOnUse" id="clip"><rect x="96" y="96" width="48" height="96"/></clipPath></defs>
        <g id="src" inkscape:label="mask print front">{}</g>
        <use id="copy" xlink:href="#pic" transform="translate(0 192)"/>{}{}"##,
        embedded(r#"id="pic" width="192" height="192" clip-path="url(#clip)""#),
        square("a", 96, 96),
        square("b", 96, 288),
    ));
    let imported = import_svg(&svg, "mask").unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    for (i, y) in [(1, 1.0), (0, 3.0)] {
        let g = group(&imported.root.children[i]);
        let print = piece(&g.children[1]);
        assert_eq!(print.action, Action::PrintFront);
        assert_placed(print, 1.0, y, 0.5, 1.0);
    }
}

#[test]
fn linked_masked_prints_stay_linked() {
    use base64::Engine;
    let dir = tempfile::tempdir().unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(PNG_1X1)
        .unwrap();
    std::fs::write(dir.path().join("art.png"), png).unwrap();
    let svg = svg_4in(&format!(
        r##"<image id="mask" {WHOLE} preserveAspectRatio="none" xlink:href="art.png"/>{}"##,
        square("a", 96, 96)
    ));
    let imported = latticecut_core::import_svg_in(&svg, "mask", Some(dir.path())).unwrap();
    let a = group(&imported.root.children[0]);
    let image = piece(&a.children[1]).image.as_ref().unwrap();
    assert!(image.href.ends_with("art.png"), "{}", image.href);
}

#[test]
fn mask_names_only_affect_prints() {
    let svg = svg_4in(&format!(
        r##"{}<path id="m1" inkscape:label="mask print" d="M0 0 H96 V96 Z" fill="#00ff00"/>{}"##,
        square("facemask", 96, 96),
        embedded(r#"id="photo" x="288" width="96" height="96""#),
    ));
    let imported = import_svg(&svg, "mask").unwrap();
    // The cut piece and the ordinary image are as ever.
    assert_eq!(names(&imported.root.children), ["photo", "facemask"]);
    assert_eq!(piece(&imported.root.children[1]).action, Action::Cut);
    assert_eq!(imported.warnings.len(), 1, "{:?}", imported.warnings);
    assert!(imported.warnings[0].contains("vector"));
}

#[test]
fn masked_bleed_and_pattern_are_settings() {
    use latticecut_core::{import_svg_with, ImportRegexes, LabelRules};
    let svg = svg_4in(&format!(
        "{}{}",
        embedded(&format!(r#"id="art" {WHOLE}"#)),
        square("a", 96, 96)
    ));
    let rules = LabelRules::new(&ImportRegexes {
        mask: "^art$".into(),
        ..ImportRegexes::default()
    })
    .unwrap();
    let imported = import_svg_with(&svg, "mask", None, &rules, 0.0).unwrap();
    let a = group(&imported.root.children[0]);
    assert_placed(piece(&a.children[1]), 1.0, 1.0, 1.0, 1.0);

    let off = LabelRules::new(&ImportRegexes {
        mask: String::new(),
        ..ImportRegexes::default()
    })
    .unwrap();
    let plain = import_svg_with(&svg, "mask", None, &off, 0.125).unwrap();
    assert_eq!(names(&plain.root.children), ["a", "art"]);
}
