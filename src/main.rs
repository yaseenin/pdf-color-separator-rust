mod app;
mod config;
mod detection;
mod pdf;
mod pricing;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("PDF Color Splitter")
            .with_inner_size([1440.0, 920.0])
            .with_min_inner_size([1000.0, 650.0]),
        ..Default::default()
    };

    eframe::run_native(
        "PDF Color Splitter",
        options,
        Box::new(|_cc| Ok(Box::new(app::PdfSplitterApp::default()))),
    )
}
