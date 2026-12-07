use crate::detection::DetectionSettings;
use crate::pdf::{self, PageInfo};
use crate::pricing::PricingSettings;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct PdfSplitterApp {
    source_path: Option<PathBuf>,
    pages: Vec<PageInfo>,
    selected: HashSet<usize>,
    textures: HashMap<usize, egui::TextureHandle>,
    detection: DetectionSettings,
    pricing: PricingSettings,
    status: String,
    error: Option<String>,
}

impl Default for PdfSplitterApp {
    fn default() -> Self {
        Self {
            source_path: None,
            pages: Vec::new(),
            selected: HashSet::new(),
            textures: HashMap::new(),
            detection: DetectionSettings::default(),
            pricing: PricingSettings::default(),
            status: "Open a PDF to begin.".into(),
            error: None,
        }
    }
}

impl PdfSplitterApp {
    fn open_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        self.status = format!("Analyzing {} ...", path.display());
        self.error = None;
        match pdf::analyze_pdf(&path, self.detection) {
            Ok(pages) => {
                let total = pages.len();
                let color = pages.iter().filter(|p| p.is_color).count();
                let bw = total.saturating_sub(color);
                self.source_path = Some(path);
                self.pages = pages;
                self.selected.clear();
                self.textures.clear();
                self.status = format!("Analysis complete: {total} pages ({color} Color, {bw} B/W).");
            }
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                self.status = "Could not open PDF.".into();
            }
        }
    }

    fn reanalyze(&mut self) {
        if let Some(path) = self.source_path.clone() {
            self.open_path(path);
        }
    }

    fn reclassify_selected(&mut self, color: bool) {
        let mut changed = 0usize;
        for page in &mut self.pages {
            if self.selected.contains(&page.source_index) {
                page.is_color = color;
                page.manually_classified = true;
                changed += 1;
            }
        }
        self.status = format!("{changed} page(s) moved to {}.", if color { "Color" } else { "B/W" });
        self.selected.clear();
    }

    fn current_indices(&self, color: bool) -> Vec<usize> {
        self.pages.iter()
            .filter(|page| page.is_color == color)
            .map(|page| page.source_index)
            .collect()
    }

    fn save_category(&mut self, color: bool) {
        let Some(source) = self.source_path.as_deref() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        let indices = self.current_indices(color);
        let suffix = if color { "color" } else { "bw" };
        let default_name = format!("{}_{}.pdf", file_stem(source), suffix);
        if let Some(output) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_file_name(&default_name)
            .save_file()
        {
            self.export_to(source, &indices, &output);
        }
    }

    fn save_both(&mut self) {
        let Some(source) = self.source_path.clone() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        if let Some(folder) = rfd::FileDialog::new().set_directory(
            source.parent().unwrap_or_else(|| Path::new("."))
        ).pick_folder() {
            let color_path = folder.join(format!("{}_color.pdf", file_stem(&source)));
            let bw_path = folder.join(format!("{}_bw.pdf", file_stem(&source)));
            let color = self.current_indices(true);
            let bw = self.current_indices(false);
            let mut messages = Vec::new();

            if !color.is_empty() {
                match pdf::export_pages(&source, &color, &color_path) {
                    Ok(()) => messages.push(format!("Color: {}", color_path.display())),
                    Err(err) => messages.push(format!("Color export failed: {err:#}")),
                }
            } else {
                messages.push("No Color pages to save".into());
            }

            if !bw.is_empty() {
                match pdf::export_pages(&source, &bw, &bw_path) {
                    Ok(()) => messages.push(format!("B/W: {}", bw_path.display())),
                    Err(err) => messages.push(format!("B/W export failed: {err:#}")),
                }
            } else {
                messages.push("No B/W pages to save".into());
            }
            self.status = messages.join(" | ");
        }
    }

    fn export_to(&mut self, source: &Path, indices: &[usize], output: &Path) {
        match pdf::export_pages(source, indices, output) {
            Ok(()) => self.status = format!("Saved {} page(s): {}", indices.len(), output.display()),
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                self.status = "PDF export failed.".into();
            }
        }
    }

    fn apply_preset(&mut self, name: &str) {
        let (sat, ratio) = match name {
            "Loose" => (0.06, 0.2),
            "Normal" => (0.12, 0.5),
            "Strict" => (0.22, 1.5),
            "Chart" => (0.04, 0.08),
            _ => return,
        };
        self.detection.saturation_threshold = sat;
        self.detection.pixel_ratio_threshold = ratio / 100.0;
        self.reanalyze();
    }

    fn render_page_panel(
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        pages: &[PageInfo],
        selected: &mut HashSet<usize>,
        textures: &mut HashMap<usize, egui::TextureHandle>,
        color: bool,
    ) {
        let title = if color { "COLOR PAGES" } else { "BLACK & WHITE PAGES" };
        let count = pages.iter().filter(|p| p.is_color == color).count();
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading(title);
                ui.label(format!("({count})"));
            });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for page in pages.iter().filter(|p| p.is_color == color) {
                    let texture = textures.entry(page.source_index).or_insert_with(|| {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [page.thumbnail_width, page.thumbnail_height],
                            &page.thumbnail_rgba,
                        );
                        ctx.load_texture(
                            format!("page-{}", page.source_index),
                            image,
                            egui::TextureOptions::LINEAR,
                        )
                    });

                    ui.horizontal(|ui| {
                        let image_response = ui.add(
                            egui::Image::new((texture.id(), egui::vec2(82.0, 110.0)))
                                .sense(egui::Sense::click()),
                        );
                        let text_response = ui.selectable_label(
                            selected.contains(&page.source_index),
                            format!(
                                "Page {}\nColor: {:.1}%\nInk: {:.1}%{}",
                                page.source_index + 1,
                                page.color_percent,
                                page.ink_percent,
                                if page.manually_classified { "\nManual" } else { "" },
                            ),
                        );
                        if image_response.clicked() || text_response.clicked() {
                            if !selected.insert(page.source_index) {
                                selected.remove(&page.source_index);
                            }
                        }
                    });
                    ui.separator();
                }
                if count == 0 {
                    ui.label("No pages in this panel.");
                }
            });
        });
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("document")
        .to_string()
}

impl eframe::App for PdfSplitterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open PDF").clicked() {
                    self.open_dialog();
                }
                if ui.button("Re-analyze").clicked() {
                    self.reanalyze();
                }
                ui.separator();
                if ui.button("Save Color").clicked() {
                    self.save_category(true);
                }
                if ui.button("Save B/W").clicked() {
                    self.save_category(false);
                }
                if ui.button("Save Both").clicked() {
                    self.save_both();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Detection preset:");
                for preset in ["Loose", "Normal", "Strict", "Chart"] {
                    if ui.button(preset).clicked() {
                        self.apply_preset(preset);
                    }
                }
                ui.separator();
                ui.label("Color sensitivity");
                let mut sat = self.detection.saturation_threshold;
                if ui.add(egui::Slider::new(&mut sat, 0.01..=0.40).step_by(0.01)).changed() {
                    self.detection.saturation_threshold = sat;
                    self.reanalyze();
                }
                ui.label("Minimum color pixels");
                let mut ratio_percent = self.detection.pixel_ratio_threshold * 100.0;
                if ui.add(egui::Slider::new(&mut ratio_percent, 0.01..=5.0).step_by(0.01)).changed() {
                    self.detection.pixel_ratio_threshold = ratio_percent / 100.0;
                    self.reanalyze();
                }
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&self.status);
                if let Some(error) = &self.error {
                    ui.colored_label(egui::Color32::DARK_RED, error);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.pages.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(100.0);
                    ui.heading("PDF Color Splitter");
                    ui.label("Open a PDF to classify its pages into Color and Black & White.");
                    if ui.button("Choose PDF").clicked() {
                        self.open_dialog();
                    }
                });
                return;
            }

            let color_count = self.pages.iter().filter(|p| p.is_color).count();
            let bw_count = self.pages.len().saturating_sub(color_count);
            ui.horizontal(|ui| {
                ui.label(format!("Document: {}", self.source_path.as_deref().unwrap().display()));
                ui.separator();
                ui.label(format!("Color: {color_count}"));
                ui.label(format!("B/W: {bw_count}"));
                ui.label(format!("Selected: {}", self.selected.len()));
                ui.separator();
                if ui.button("Move Selected to Color").clicked() {
                    self.reclassify_selected(true);
                }
                if ui.button("Move Selected to B/W").clicked() {
                    self.reclassify_selected(false);
                }
                if ui.button("Clear Selection").clicked() {
                    self.selected.clear();
                }
            });

            ui.separator();
            ui.columns(2, |columns| {
                Self::render_page_panel(
                    ctx, &mut columns[0], &self.pages, &mut self.selected, &mut self.textures, true,
                );
                Self::render_page_panel(
                    ctx, &mut columns[1], &self.pages, &mut self.selected, &mut self.textures, false,
                );
            });

            ui.separator();
            let estimate = self.pricing.calculate(color_count, bw_count, "None");
            ui.label(format!(
                "Current default estimate (Regular Paper, no binding): ₹{estimate:.2}"
            ));
        });
    }
}
