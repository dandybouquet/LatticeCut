//! Exporting the Print view's pages as a PDF, at real size.
//!
//! The PDF is drawn from the pages' items, not by the webview's printing, so
//! it is the same on every platform and no printer's margins can move or
//! shrink it. Each picture is stored once, however many pieces show it.

use std::collections::HashMap;
use std::io::Cursor;

use base64::Engine;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader,
};
use kurbo::{Affine, BezPath, PathEl};
use latticecut_core::PieceImage;
use latticecut_device::{LogLevel, Size};
use pdf_writer::types::Predictor;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, TextStr};
use serde::Deserialize;
use tauri::AppHandle;
use ts_rs::TS;

use crate::log;

/// PDF points per inch.
const PT: f64 = 72.0;
/// Outline width of vector items, inches, as on printed pages (`itemSvg`).
const STROKE: f32 = 0.01;

/// One thing drawn on a page: an outline, or a picture clipped to it.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct PdfItem {
    /// Outline as SVG path data, in piece coordinates.
    pub path: String,
    /// Filled in `color`, else only outlined in it.
    pub filled: bool,
    /// `#rrggbb` or `#rgb`.
    pub color: String,
    /// Picture drawn inside the outline, in place of the color.
    pub image: Option<PieceImage>,
    /// Piece to page coordinates, as an SVG matrix.
    pub matrix: [f64; 6],
}

/// One page: its size and what is on it, bottom-most first, in inches from
/// its top left.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct PdfPage {
    /// Page size.
    pub size: Size,
    /// Edge left unprinted: anything reaching into it is cut off there.
    pub margin: f64,
    /// What is drawn on it.
    pub items: Vec<PdfItem>,
}

/// Writes `pages` to a PDF at `path`.
#[tauri::command]
pub async fn export_pdf(
    app: AppHandle,
    path: String,
    title: String,
    pages: Vec<PdfPage>,
) -> Result<(), String> {
    let file = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let pdf = pages_to_pdf(&title, &pages)?;
        std::fs::write(&file, pdf).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match &result {
        Ok(()) => log::log(&app, LogLevel::Info, &format!("exported {path}")),
        Err(e) => log::log(
            &app,
            LogLevel::Error,
            &format!("couldn't export {path}: {e}"),
        ),
    }
    result
}

/// A PDF of `pages`. It asks viewers not to scale it when printing and, with
/// more than one page, to print double-sided, flipping on the long edge.
fn pages_to_pdf(title: &str, pages: &[PdfPage]) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("there is nothing to print".into());
    }
    let mut next = Ref::new(1);
    let (catalog, page_tree, info) = (next.bump(), next.bump(), next.bump());
    let ids: Vec<Ref> = pages.iter().map(|_| next.bump()).collect();

    let mut pdf = Pdf::new();
    let mut root = pdf.catalog(catalog);
    root.pages(page_tree);
    let mut prefs = root.viewer_preferences();
    prefs.insert(Name(b"PrintScaling")).primitive(Name(b"None"));
    if pages.len() > 1 {
        prefs
            .insert(Name(b"Duplex"))
            .primitive(Name(b"DuplexFlipLongEdge"));
    }
    prefs.finish();
    root.finish();
    pdf.pages(page_tree)
        .kids(ids.iter().copied())
        .count(i32::try_from(ids.len()).map_err(|e| e.to_string())?);
    pdf.document_info(info)
        .title(TextStr(title))
        .producer(TextStr("LatticeCut"));

    let mut pictures: HashMap<&str, Ref> = HashMap::new();
    for (id, page) in ids.into_iter().zip(pages) {
        // Page inches, y down, to PDF points, y up.
        let to_pdf = Affine::new([PT, 0.0, 0.0, -PT, 0.0, page.size.height * PT]);
        let mut content = Content::new();
        let mut used: Vec<Ref> = Vec::new();
        let m = page.margin.max(0.0);
        let inside = |v: f64| ((v - 2.0 * m).max(0.0) * PT) as f32;
        content.rect(
            (m * PT) as f32,
            (m * PT) as f32,
            inside(page.size.width),
            inside(page.size.height),
        );
        content.clip_nonzero().end_path();
        for item in &page.items {
            let outline = BezPath::from_svg(&item.path).map_err(|e| format!("bad outline: {e}"))?;
            content.save_state();
            content.transform(matrix(to_pdf * Affine::new(item.matrix)));
            if let Some(image) = &item.image {
                let picture = match pictures.get(image.href.as_str()) {
                    Some(&r) => r,
                    None => {
                        let r = add_picture(&mut pdf, &mut next, &image.href)?;
                        pictures.insert(&image.href, r);
                        r
                    }
                };
                if !used.contains(&picture) {
                    used.push(picture);
                }
                draw(&mut content, &outline);
                content.clip_nonzero().end_path();
                // A PDF picture fills the unit square, bottom row at y 0.
                let square = Affine::new([image.width, 0.0, 0.0, -image.height, 0.0, image.height]);
                content.transform(matrix(Affine::new(image.matrix) * square));
                content.x_object(Name(picture_name(picture).as_bytes()));
            } else {
                let [r, g, b] = rgb(&item.color)?;
                content
                    .set_fill_rgb(r, g, b)
                    .set_stroke_rgb(r, g, b)
                    .set_line_width(STROKE);
                draw(&mut content, &outline);
                if item.filled {
                    content.fill_even_odd_and_stroke();
                } else {
                    content.stroke();
                }
            }
            content.restore_state();
        }
        let contents = next.bump();
        let (w, h) = (page.size.width * PT, page.size.height * PT);
        let mut out = pdf.page(id);
        out.parent(page_tree)
            .media_box(Rect::new(0.0, 0.0, w as f32, h as f32))
            .contents(contents);
        let mut resources = out.resources();
        let mut objects = resources.x_objects();
        for r in used {
            objects.pair(Name(picture_name(r).as_bytes()), r);
        }
        objects.finish();
        resources.finish();
        out.finish();
        pdf.stream(contents, &content.finish());
    }
    Ok(pdf.finish())
}

fn picture_name(r: Ref) -> String {
    format!("P{}", r.get())
}

fn matrix(m: Affine) -> [f32; 6] {
    m.as_coeffs().map(|v| v as f32)
}

/// Adds `path` to the current path.
fn draw(content: &mut Content, path: &BezPath) {
    let f = |p: kurbo::Point| (p.x as f32, p.y as f32);
    let mut at = kurbo::Point::ZERO;
    let mut start = at;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                content.move_to(f(p).0, f(p).1);
                start = p;
                at = p;
            }
            PathEl::LineTo(p) => {
                content.line_to(f(p).0, f(p).1);
                at = p;
            }
            PathEl::QuadTo(q, p) => {
                // PDF only has cubic curves.
                let (a, b) = (at.lerp(q, 2.0 / 3.0), p.lerp(q, 2.0 / 3.0));
                content.cubic_to(f(a).0, f(a).1, f(b).0, f(b).1, f(p).0, f(p).1);
                at = p;
            }
            PathEl::CurveTo(a, b, p) => {
                content.cubic_to(f(a).0, f(a).1, f(b).0, f(b).1, f(p).0, f(p).1);
                at = p;
            }
            PathEl::ClosePath => {
                content.close_path();
                at = start;
            }
        }
    }
}

/// A `#rrggbb` or `#rgb` color, each channel 0 to 1.
fn rgb(color: &str) -> Result<[f32; 3], String> {
    let bad = || format!("unknown color {color}");
    let hex = color.strip_prefix('#').ok_or_else(bad)?;
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()
        .ok_or_else(bad)?;
    let channels = match digits[..] {
        [r, g, b] => [r * 17, g * 17, b * 17],
        [r, r2, g, g2, b, b2] => [r * 16 + r2, g * 16 + g2, b * 16 + b2],
        _ => return Err(bad()),
    };
    Ok(channels.map(|c| f32::from(c) / 255.0))
}

/// Reads a picture from its `data:` URI or file.
fn read_picture(href: &str) -> Result<Vec<u8>, String> {
    if !href.starts_with("data:") {
        return std::fs::read(href).map_err(|e| format!("{href} can't be read: {e}"));
    }
    href.split_once(";base64,")
        .ok_or_else(|| "not base64".to_owned())
        .and_then(|(_, data)| {
            let data: String = data.split_whitespace().collect();
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|e| e.to_string())
        })
        .map_err(|e| format!("an embedded picture can't be read: {e}"))
}

/// Adds a picture as the webview shows it. JPEGs are stored as they are;
/// photos stored sideways are turned, and every other format is stored
/// losslessly.
fn add_picture(pdf: &mut Pdf, next: &mut Ref, href: &str) -> Result<Ref, String> {
    let data = read_picture(href)?;
    let name = if href.starts_with("data:") {
        "an embedded picture"
    } else {
        href
    };
    let fail = |e: image::ImageError| format!("{name} can't be read: {e}");
    let format = image::guess_format(&data).map_err(fail)?;
    let mut decoder = ImageReader::with_format(Cursor::new(&data), format)
        .into_decoder()
        .map_err(fail)?;
    let id = next.bump();
    let turn = match format {
        ImageFormat::Jpeg => decoder.orientation().unwrap_or(Orientation::NoTransforms),
        _ => Orientation::NoTransforms,
    };
    let (w, h) = decoder.dimensions();
    if format == ImageFormat::Jpeg
        && turn == Orientation::NoTransforms
        && decoder.original_color_type() == ExtendedColorType::Rgb8
    {
        let mut out = pdf.image_xobject(id, &data);
        out.filter(Filter::DctDecode);
        out.width(w as i32).height(h as i32).bits_per_component(8);
        out.color_space().device_rgb();
        return Ok(id);
    }
    let mut picture = DynamicImage::from_decoder(decoder).map_err(fail)?;
    picture.apply_orientation(turn);
    let (w, h) = (picture.width(), picture.height());
    let mask = if picture.color().has_alpha() {
        let alpha: Vec<u8> = picture.to_rgba8().pixels().map(|p| p.0[3]).collect();
        alpha.iter().any(|&a| a < 255).then_some(alpha)
    } else {
        None
    };
    let mask_id = mask.is_some().then(|| next.bump());
    let colors = packed(&picture.into_rgb8(), w, h, ExtendedColorType::Rgb8).map_err(fail)?;
    let mut out = pdf.image_xobject(id, &colors);
    out.filter(Filter::FlateDecode);
    out.decode_parms()
        .predictor(Predictor::PngOptimum)
        .colors(3)
        .columns(w as i32);
    out.width(w as i32).height(h as i32).bits_per_component(8);
    out.color_space().device_rgb();
    if let Some(mask_id) = mask_id {
        out.s_mask(mask_id);
    }
    out.finish();
    if let (Some(alpha), Some(mask_id)) = (mask, mask_id) {
        let alpha = packed(&alpha, w, h, ExtendedColorType::L8).map_err(fail)?;
        let mut out = pdf.image_xobject(mask_id, &alpha);
        out.filter(Filter::FlateDecode);
        out.decode_parms()
            .predictor(Predictor::PngOptimum)
            .colors(1)
            .columns(w as i32);
        out.width(w as i32).height(h as i32).bits_per_component(8);
        out.color_space().device_gray();
    }
    Ok(id)
}

/// Compresses 8-bit pixels as PNG does, which PDF readers understand: the
/// data of a PNG's `IDAT` chunks.
fn packed(pixels: &[u8], w: u32, h: u32, color: ExtendedColorType) -> image::ImageResult<Vec<u8>> {
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Default, FilterType::Adaptive)
        .write_image(pixels, w, h, color)?;
    let mut out = Vec::with_capacity(png.len());
    // After the 8-byte signature: length, type, data and checksum each.
    let mut rest = &png[8..];
    while let Some((len, tail)) = rest.split_first_chunk::<4>() {
        let len = u32::from_be_bytes(*len) as usize;
        if tail.starts_with(b"IDAT") {
            out.extend_from_slice(&tail[4..4 + len]);
        }
        rest = &tail[4 + len + 4..];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: f64, height: f64, items: Vec<PdfItem>) -> PdfPage {
        PdfPage {
            size: Size::new(width, height),
            margin: 0.125,
            items,
        }
    }

    fn square(image: Option<&str>) -> PdfItem {
        PdfItem {
            path: "M0 0H2V1Q1 2 0 1Z".into(),
            filled: true,
            color: "#ff0000".into(),
            image: image.map(|href| {
                let json = serde_json::json!({
                    "href": href, "width": 4.0, "height": 2.0, "matrix": [0.5, 0, 0, 0.5, 0, 0]
                });
                serde_json::from_value(json).unwrap()
            }),
            matrix: [1.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        }
    }

    fn text(pages: &[PdfPage]) -> String {
        String::from_utf8_lossy(&pages_to_pdf("Cards", pages).unwrap()).into_owned()
    }

    fn encoded(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn pages_are_real_size_and_ask_not_to_be_scaled() {
        let pages = [
            page(8.5, 11.0, vec![square(None)]),
            page(12.0, 12.0, vec![]),
        ];
        let pdf = text(&pages);
        assert!(pdf.contains("/MediaBox [0 0 612 792]"), "{pdf}");
        assert!(pdf.contains("/MediaBox [0 0 864 864]"));
        assert!(pdf.contains("/PrintScaling /None"));
        assert!(pdf.contains("/Duplex /DuplexFlipLongEdge"));
        // (1, 1) in from the top left, at 72 points to the inch.
        assert!(pdf.contains("72 0 0 -72 72 720 cm"), "{pdf}");
        // Nothing is drawn in the 0.125 in margin.
        assert!(pdf.contains("9 9 594 774 re\nW\nn\n"), "{pdf}");
        assert!(!text(&pages[..1]).contains("/Duplex"));
    }

    #[test]
    fn pictures_of_every_format_are_stored_once() {
        let dir = tempfile::tempdir().unwrap();
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::WebP,
            ImageFormat::Bmp,
        ] {
            let file = dir.path().join("picture");
            std::fs::write(&file, encoded(DynamicImage::new_rgb8(4, 2), format)).unwrap();
            let item = square(Some(&file.to_string_lossy()));
            let sheet = page(8.5, 11.0, vec![item.clone(), item]);
            let pdf = text(&[sheet.clone(), sheet]);
            assert_eq!(pdf.matches("/Subtype /Image").count(), 1, "{format:?}");
        }
    }

    #[test]
    fn transparency_is_kept() {
        let png = encoded(DynamicImage::new_rgba8(4, 2), ImageFormat::Png);
        let href = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        );
        assert!(text(&[page(8.5, 11.0, vec![square(Some(&href))])]).contains("/SMask"));
    }

    #[test]
    fn bad_pages_are_errors() {
        let error = |item| pages_to_pdf("t", &[page(8.5, 11.0, vec![item])]).unwrap_err();
        let e = error(square(Some("/no/such.png")));
        assert!(e.contains("/no/such.png"), "{e}");
        error(square(Some("data:image/png;base64,AAAA")));
        let mut item = square(None);
        item.color = "red".into();
        error(item);
        assert!(pages_to_pdf("t", &[]).is_err());
    }

    #[test]
    fn short_colors_are_understood() {
        assert_eq!(rgb("#f00").unwrap(), [1.0, 0.0, 0.0]);
    }
}
