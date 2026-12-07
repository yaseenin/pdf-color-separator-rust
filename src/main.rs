mod app;
mod config;
mod detection;
mod page_ranges;
mod pdf;
mod pricing;
mod print;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("PDF Color Splitter & Smart Printer v4")
            .with_inner_size([1440.0, 920.0])
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "PDF Color Splitter & Smart Printer v4",
        options,
        Box::new(move |_cc| {
            let mut application = app::PdfSplitterApp::default();
            if let Some(path) = initial_path.clone() {
                application.open_path(path);
            }
            Ok(Box::new(application))
        }),
    )
}
