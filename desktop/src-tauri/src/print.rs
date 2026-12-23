//! Printing at real size on Linux.
//!
//! WebKitGTK lays a page out inside the printer's unprintable margins: it
//! moves the page in by the margin and shrinks it to the width that is left,
//! whatever the document's `@page` says and whatever scale the print dialog
//! shows. Print then cut needs real size, so [`use_real_size`] starts every
//! print with a page setup that has no margins, which the dialog keeps.
//! Anything in the unprintable margins is cut off instead. Other webviews
//! follow `@page`.

#[cfg(target_os = "linux")]
pub use linux::{use_real_size, PrintPaper};

/// Sets the paper size of the next print, inches; call before
/// `window.print()`. Does nothing where the webview follows `@page`.
#[tauri::command]
pub fn set_print_paper(app: tauri::AppHandle, width: f64, height: f64) -> Result<(), String> {
    let ok = |v: f64| v.is_finite() && v > 0.0;
    if !ok(width) || !ok(height) {
        return Err("the paper size must be positive".into());
    }
    #[cfg(target_os = "linux")]
    linux::set_paper(&app, width, height);
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    Ok(())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Mutex;

    use gtk::{PageOrientation, PageSetup, PaperSize, Unit};
    use tauri::{AppHandle, Manager, WebviewWindow};
    use webkit2gtk::{PrintOperationExt, WebViewExt};

    /// How close a size must be to a standard paper to count as it, inches.
    const SAME_SIZE: f64 = 0.02;

    /// Paper size of the next print, inches; `None` leaves WebKit's default.
    #[derive(Default)]
    pub struct PrintPaper(Mutex<Option<(f64, f64)>>);

    pub fn set_paper(app: &AppHandle, width: f64, height: f64) {
        let state = app.state::<PrintPaper>();
        *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((width, height));
    }

    /// Makes `window`'s prints use [`PrintPaper`] without margins.
    pub fn use_real_size(window: &WebviewWindow) -> tauri::Result<()> {
        let app = window.app_handle().clone();
        window.with_webview(move |webview| {
            webview.inner().connect_print(move |_, operation| {
                let state = app.state::<PrintPaper>();
                let paper = *state.0.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((width, height)) = paper {
                    operation.set_page_setup(&page_setup(width, height));
                }
                // Not handled: WebKit goes on to show the print dialog.
                false
            });
        })
    }

    /// A page setup for `width` x `height` in paper with no margins. A
    /// standard size keeps its name, so the printer picks the right paper.
    pub(super) fn page_setup(width: f64, height: f64) -> PageSetup {
        // Paper sizes are upright; sideways paper is turned.
        let (w, h) = (width.min(height), width.max(height));
        let near = |a: f64, b: f64| (a - b).abs() < SAME_SIZE;
        let size = PaperSize::paper_sizes(false)
            .into_iter()
            .find(|p| near(p.width(Unit::Inch), w) && near(p.height(Unit::Inch), h))
            .unwrap_or_else(|| {
                let label = format!("{w} x {h} in");
                PaperSize::new_custom("latticecut_custom", &label, w, h, Unit::Inch)
            });
        let setup = PageSetup::new();
        setup.set_paper_size(&size);
        setup.set_orientation(if width > height {
            PageOrientation::Landscape
        } else {
            PageOrientation::Portrait
        });
        setup.set_top_margin(0.0, Unit::Inch);
        setup.set_bottom_margin(0.0, Unit::Inch);
        setup.set_left_margin(0.0, Unit::Inch);
        setup.set_right_margin(0.0, Unit::Inch);
        setup
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use gtk::{PageSetup, Unit};

    use super::linux::page_setup;

    #[test]
    fn page_setups_are_real_size() {
        // GTK needs a display, which a build machine may not have.
        if gtk::init().is_err() {
            eprintln!("skipped: no display");
            return;
        }
        let name = |s: &PageSetup| s.paper_size().name().unwrap_or_default().to_string();
        for (w, h, paper) in [
            (8.5, 11.0, "na_letter"),
            (11.0, 8.5, "na_letter"),
            (8.27, 11.69, "iso_a4"),
            (12.0, 12.0, "latticecut_custom"),
        ] {
            let s = page_setup(w, h);
            assert_eq!(name(&s), paper, "{w} x {h}");
            // The printable page is the whole paper, the right way round.
            assert!((s.page_width(Unit::Inch) - w).abs() < 0.02, "{w} x {h}");
            assert!((s.page_height(Unit::Inch) - h).abs() < 0.02, "{w} x {h}");
        }
    }
}
