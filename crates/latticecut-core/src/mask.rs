//! Masked prints: one picture holding the art for many pieces.
//!
//! On import, an image marked as a mask makes no piece of its own. Instead,
//! every cut outline it touches gets a print piece holding its part of the
//! picture, attached to the cut pieces so the art moves with them.

use std::io::Cursor;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use image::codecs::png::PngEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader};
use kurbo::{Affine, BezPath, PathEl, Rect, Shape};

use crate::import::{path_data, round};
use crate::project::{new_id, Action, Group, Node, Piece, PieceImage};
use crate::{Color, Transform};

/// How far flattened curves may stray from the real ones, inches.
const FLATTEN_TOLERANCE: f64 = 0.001;

/// Longest segment of a rounded corner, as a fraction of its radius.
const ROUND_STEP: f64 = 0.1;

/// Prints smaller than this are dropped, square inches.
const MIN_AREA: f64 = 1e-4;

/// Pixels kept around a cropped picture, so its edges blend like the original.
const CROP_PADDING: f64 = 2.0;

/// Regions as polygons: each is an outer contour followed by its holes.
type Region = Vec<Vec<Vec<[f64; 2]>>>;

/// An image marked as a mask, in canvas coordinates (inches).
#[derive(Debug, Clone)]
pub(crate) struct MaskedPrint {
    /// Name of the image, given to the pieces made from it.
    pub name: String,
    /// Side(s) it prints on.
    pub action: Action,
    /// The picture; its matrix maps to the canvas.
    pub image: PieceImage,
    /// What is visible of the picture: its box, or the clip it is inside.
    pub outline: BezPath,
}

/// Gives every cut unit in `nodes` a print piece for each of `masks` (bottom
/// first) that its outline, grown by `bleed` inches, overlaps.
///
/// A unit is a top-most attachment, or a cut piece outside any attachment,
/// which is turned into one. Group transforms must be identity, as they are
/// during an import. Returns the names of masks that touched nothing.
pub(crate) fn attach_masked_prints(
    nodes: &mut [Node],
    masks: &[MaskedPrint],
    bleed: f64,
) -> Vec<String> {
    let mut sources: Vec<Source> = masks.iter().rev().map(Source::new).collect();
    attach(nodes, &mut sources, bleed);
    sources
        .iter()
        .rev()
        .filter(|s| !s.used)
        .map(|s| s.mask.name.clone())
        .collect()
}

fn attach(nodes: &mut [Node], sources: &mut [Source], bleed: f64) {
    for node in nodes {
        if let Node::Group(g) = node {
            if !g.attached {
                attach(&mut g.children, sources, bleed);
                continue;
            }
        }
        let outline = cut_outline(node, bleed);
        if outline.is_empty() {
            continue;
        }
        let prints: Vec<Node> = sources
            .iter_mut()
            .filter_map(|s| s.print(&outline))
            .map(Node::Piece)
            .collect();
        if prints.is_empty() {
            continue;
        }
        match node {
            Node::Group(g) => g.children.extend(prints),
            Node::Piece(p) => {
                let mut children = vec![Node::Piece(p.clone())];
                children.extend(prints);
                *node = Node::Group(Group {
                    id: new_id(),
                    name: p.name.clone(),
                    attached: true,
                    canvas_transform: Transform::IDENTITY,
                    children,
                });
            }
        }
    }
}

/// The union of the cut shapes in `node`, grown by `bleed`.
fn cut_outline(node: &Node, bleed: f64) -> Region {
    let shapes: Region = node
        .pieces()
        .into_iter()
        .filter(|p| p.action == Action::Cut)
        .filter_map(|p| {
            let mut path = BezPath::from_svg(&p.path).ok()?;
            path.apply_affine(p.canvas_transform.affine());
            // Compound paths have holes wherever the app shows them: even-odd.
            Some(region(&path, FillRule::EvenOdd))
        })
        .flatten()
        .collect();
    grow(&shapes.simplify_shape(FillRule::NonZero), bleed)
}

/// The area `path` encloses. Open subpaths are closed, as when filling.
fn region(path: &BezPath, rule: FillRule) -> Region {
    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    kurbo::flatten(path, FLATTEN_TOLERANCE, |el| match el {
        PathEl::MoveTo(p) => contours.push(vec![[p.x, p.y]]),
        PathEl::LineTo(p) => {
            if let Some(c) = contours.last_mut() {
                c.push([p.x, p.y]);
            }
        }
        _ => {}
    });
    contours.retain(|c| c.len() > 2);
    contours.simplify_shape(rule)
}

/// Every point within `by` of `shapes`, which must not overlap each other.
/// Corners are rounded, so the distance is the same all the way around.
fn grow(shapes: &Region, by: f64) -> Region {
    if by <= 0.0 || shapes.is_empty() {
        return shapes.clone();
    }
    let style = OutlineStyle::new(by).line_join(LineJoin::Round(ROUND_STEP));
    shapes.outline(&style)
}

fn area(shapes: &Region) -> f64 {
    // Holes run the other way around, so they subtract.
    let twice: f64 = shapes
        .iter()
        .flatten()
        .flat_map(|c| c.iter().zip(c.iter().cycle().skip(1)))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    (twice / 2.0).abs()
}

fn to_path(shapes: &Region) -> BezPath {
    let mut out = BezPath::new();
    for contour in shapes.iter().flatten() {
        for (i, &[x, y]) in contour.iter().enumerate() {
            if i == 0 {
                out.move_to((x, y));
            } else {
                out.line_to((x, y));
            }
        }
        out.close_path();
    }
    out
}

/// A mask ready to be cut up.
struct Source<'a> {
    mask: &'a MaskedPrint,
    visible: Region,
    /// The decoded picture, if it is embedded and can be cropped.
    pixels: Option<Pixels>,
    used: bool,
}

impl<'a> Source<'a> {
    fn new(mask: &'a MaskedPrint) -> Self {
        Self {
            mask,
            visible: region(&mask.outline, FillRule::NonZero),
            pixels: Pixels::decode(&mask.image.href),
            used: false,
        }
    }

    /// The print piece for the part of the picture inside `outline`, if any.
    fn print(&mut self, outline: &Region) -> Option<Piece> {
        let shapes = outline.overlay(&self.visible, OverlayRule::Intersect, FillRule::NonZero);
        if area(&shapes) < MIN_AREA {
            return None;
        }
        self.used = true;
        let mut path = to_path(&shapes);
        let bounds = path.bounding_box();
        let mut image = self
            .pixels
            .as_ref()
            .and_then(|p| p.crop(&self.mask.image, bounds))
            .unwrap_or_else(|| self.mask.image.clone());
        let to_local = Affine::translate((-bounds.x0, -bounds.y0));
        path.apply_affine(to_local);
        image.matrix = (to_local * Affine::new(image.matrix)).as_coeffs();
        Some(Piece {
            id: new_id(),
            name: self.mask.name.clone(),
            path: path_data(&path),
            color: Color::BLACK,
            filled: false,
            action: self.mask.action,
            canvas_transform: Transform::translate(round(bounds.x0), round(bounds.y0)),
            image: Some(image),
        })
    }
}

struct Pixels {
    image: DynamicImage,
    icc: Option<Vec<u8>>,
}

impl Pixels {
    /// Decodes an embedded picture. `None` for linked files, for pictures
    /// that can't be decoded, and for ones with an EXIF rotation, which would
    /// be lost; those are kept whole.
    fn decode(href: &str) -> Option<Self> {
        let (_, data) = href.strip_prefix("data:")?.split_once(";base64,")?;
        let bytes = BASE64.decode(data).ok()?;
        let mut decoder = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?
            .into_decoder()
            .ok()?;
        if decoder.orientation().ok()? != Orientation::NoTransforms {
            return None;
        }
        let icc = decoder.icc_profile().ok()?;
        let image = DynamicImage::from_decoder(decoder).ok()?;
        Some(Self { image, icc })
    }

    /// The part of `image` (whose pixels these are) covering `bounds` in the
    /// coordinates its matrix maps to. `None` if cropping saves nothing.
    fn crop(&self, image: &PieceImage, bounds: Rect) -> Option<PieceImage> {
        let matrix = Affine::new(image.matrix);
        if matrix.determinant().abs() < 1e-12 {
            return None;
        }
        let (pw, ph) = (
            f64::from(self.image.width()),
            f64::from(self.image.height()),
        );
        let (sx, sy) = (image.width / pw, image.height / ph);
        let pixel_to_canvas = matrix * Affine::scale_non_uniform(sx, sy);
        let wanted = pixel_to_canvas
            .inverse()
            .transform_rect_bbox(bounds)
            .inflate(CROP_PADDING, CROP_PADDING)
            .expand()
            .intersect(Rect::new(0.0, 0.0, pw, ph));
        if wanted.width() < 1.0 || wanted.height() < 1.0 {
            return None;
        }
        // Whole numbers within the picture, so they fit.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let [x, y, w, h] =
            [wanted.x0, wanted.y0, wanted.width(), wanted.height()].map(|v| v as u32);
        let mut png = Vec::new();
        let mut encoder = PngEncoder::new(&mut png);
        if let Some(icc) = &self.icc {
            encoder.set_icc_profile(icc.clone()).ok()?;
        }
        self.image
            .crop_imm(x, y, w, h)
            .write_with_encoder(encoder)
            .ok()?;
        let href = format!("data:image/png;base64,{}", BASE64.encode(&png));
        (href.len() < image.href.len()).then(|| PieceImage {
            href,
            width: wanted.width() * sx,
            height: wanted.height() * sy,
            matrix: (matrix * Affine::translate((wanted.x0 * sx, wanted.y0 * sy))).as_coeffs(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{ParamCurveNearest, Point};

    const BLEED: f64 = 0.125;

    fn shape(d: &str) -> Region {
        region(&BezPath::from_svg(d).unwrap(), FillRule::EvenOdd)
    }

    fn assert_close(a: f64, b: f64, tolerance: f64) {
        assert!((a - b).abs() < tolerance, "{a} != {b}");
    }

    fn inside(shapes: &Region, p: Point) -> bool {
        to_path(shapes).winding(p) != 0
    }

    fn distance(shapes: &Region, p: Point) -> f64 {
        to_path(shapes)
            .segments()
            .map(|s| s.nearest(p, 1e-9).distance_sq)
            .fold(f64::INFINITY, f64::min)
            .sqrt()
    }

    /// Checks `grown` against the definition of growing, at points all over:
    /// inside exactly where the source is within `by`.
    fn assert_grown(source: &Region, grown: &Region, by: f64) {
        let b = to_path(source).bounding_box().inflate(0.3, 0.3);
        for i in 0..80 {
            for j in 0..80 {
                let p = Point::new(
                    b.x0 + b.width() * f64::from(i) / 79.3,
                    b.y0 + b.height() * f64::from(j) / 79.3,
                );
                let d = if inside(source, p) {
                    0.0
                } else {
                    distance(source, p)
                };
                if (d - by).abs() > 0.001 {
                    assert_eq!(inside(grown, p), d < by, "{p:?} is {d} from the shape");
                }
            }
        }
        for &[x, y] in grown.iter().flatten().flatten() {
            // Arcs are made of chords, which cut in by up to 0.00016 in.
            assert_close(distance(source, Point::new(x, y)), by, 2e-4);
        }
        // Cleaning up a shape that crosses itself would change it.
        let clean = grown.simplify_shape(FillRule::EvenOdd);
        assert_close(area(&clean), area(grown), 1e-6);
    }

    #[test]
    fn square_grows_evenly_with_round_corners() {
        let square = shape("M0 0 H1 V1 H0 Z");
        let grown = grow(&square, BLEED);
        assert_grown(&square, &grown, BLEED);
        let b = to_path(&grown).bounding_box();
        assert_close(b.x0, -BLEED, 1e-5);
        assert_close(b.y1, 1.0 + BLEED, 1e-5);
        let expected = 1.0 + 4.0 * BLEED + std::f64::consts::PI * BLEED * BLEED;
        assert_close(area(&grown), expected, 1e-3);
    }

    #[test]
    fn concave_shapes_grow_cleanly() {
        for d in [
            "M0 0 H2 V0.5 H0.5 V2 H0 Z",
            // The same, drawn the other way around.
            "M0 0 V2 H0.5 V0.5 H2 V0 Z",
            // A star with sharp points and notches.
            "M1 0 L1.2 0.8 L2 1 L1.2 1.2 L1 2 L0.8 1.2 L0 1 L0.8 0.8 Z",
            // A slot narrower than twice the bleed, which closes.
            "M0 0 H0.9 V1 H1.1 V0 H2 V2 H0 Z",
            // A curvy blob with a tight inner bend.
            "M0 0 C1 0 1 1 1 1 C1 1 1 0 2 0 C2 2 0 2 0 0 Z",
            // A ring, and a hole too small to survive.
            "M0 0 H2 V2 H0 Z M0.5 0.5 V1.5 H1.5 V0.5 Z M0.1 0.1 V0.2 H0.2 V0.1 Z",
        ] {
            let source = shape(d);
            assert_grown(&source, &grow(&source, BLEED), BLEED);
        }
    }

    #[test]
    fn holes_shrink_or_close() {
        let ring = grow(&shape("M0 0 H2 V2 H0 Z M0.5 0.5 H1.5 V1.5 H0.5 Z"), BLEED);
        assert_eq!(ring.iter().map(Vec::len).collect::<Vec<_>>(), [2]);
        let mut hole = BezPath::new();
        hole.extend(to_path(&vec![vec![ring[0][1].clone()]]));
        assert_close(hole.bounding_box().width(), 0.75, 1e-5);

        let small = grow(&shape("M0 0 H2 V2 H0 Z M1 1 H1.2 V1.2 H1 Z"), BLEED);
        assert_eq!(small.iter().map(Vec::len).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn no_bleed_keeps_the_shape() {
        let l = shape("M0 0 H2 V0.5 H0.5 V2 H0 Z");
        assert_eq!(grow(&l, 0.0), l);
    }

    #[test]
    fn crops_keep_pixels_where_they_were() {
        // Noise compresses badly, so cropping pays off.
        let mut seed = 1u32;
        let pixels = image::RgbaImage::from_fn(100, 50, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, _] = seed.to_be_bytes();
            image::Rgba([a, b, c, 255])
        });
        let mut png = Vec::new();
        pixels
            .write_with_encoder(PngEncoder::new(&mut png))
            .unwrap();
        // Rotated a quarter turn and scaled, with a box unlike its pixel size.
        let matrix = Affine::translate((5.0, 1.0))
            * Affine::rotate(std::f64::consts::FRAC_PI_2)
            * Affine::scale(0.01);
        let whole = PieceImage {
            href: format!("data:image/png;base64,{}", BASE64.encode(&png)),
            width: 200.0,
            height: 100.0,
            matrix: matrix.as_coeffs(),
        };
        let bounds = Rect::new(4.3, 1.5, 4.6, 2.1);
        let source = Pixels::decode(&whole.href).unwrap();
        let cropped = source.crop(&whole, bounds).unwrap();
        let part = Pixels::decode(&cropped.href).unwrap();
        assert!(part.image.width() <= 36 && part.image.height() <= 21);

        let at = |src: &Pixels, im: &PieceImage, p: Point| {
            let q = Affine::new(im.matrix).inverse() * p;
            let (w, h) = (f64::from(src.image.width()), f64::from(src.image.height()));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (x, y) = ((q.x / im.width * w) as u32, (q.y / im.height * h) as u32);
            *src.image.to_rgba8().get_pixel(x, y)
        };
        for i in 0..15 {
            for j in 0..30 {
                // Pixel centers: each pixel is 0.02 in.
                let p = Point::new(
                    bounds.x0 + 0.01 + 0.02 * f64::from(i),
                    bounds.y0 + 0.01 + 0.02 * f64::from(j),
                );
                assert_eq!(at(&source, &whole, p), at(&part, &cropped, p), "{p:?}");
            }
        }
    }
}
