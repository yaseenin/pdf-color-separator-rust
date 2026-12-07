use crate::config::AppConfig;
use crate::detection::DetectionSettings;
use crate::pdf::{self, PageInfo};
use crate::pricing::{PriceMode, PricingSettings};
use crate::print;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone)]
struct PageState {
    source_index: usize,
    is_color: bool,
    manually_classified: bool,
    rotation_degrees: i32,
}

struct WorkspaceSnapshot {
    deleted: HashSet<usize>,
    states: Vec<PageState>,
}

enum AnalysisMessage {
    Progress(usize, usize),
    Finished(PathBuf, Result<Vec<PageInfo>, String>),
}

pub struct PdfSplitterApp {
    source_path: Option<PathBuf>,
    pages: Vec<PageInfo>,
    selected: HashSet<usize>,
    last_selected: Option<usize>,
    deleted: HashSet<usize>,
    undo_stack: Vec<WorkspaceSnapshot>,
    range_input: String,
    textures: HashMap<usize, egui::TextureHandle>,
    preview_page: Option<usize>,
    preview_texture: Option<(usize, egui::TextureHandle)>,
    preview_zoom: f32,
    detection: DetectionSettings,
    pricing: PricingSettings,
    config: AppConfig,
    binding_type: String,
    zoom_level: String,
    view_mode: String,
    price_editor_open: bool,
    edit_mode_name: String,
    edit_mode: PriceMode,
    new_mode_name: String,
    binding_editor_open: bool,
    binding_edit_type: String,
    binding_edit_prices: [f64; 5],
    bill_open: bool,
    print_dialog_open: bool,
    print_mode: String,
    printers: Vec<String>,
    color_printer: String,
    bw_printer: String,
    copies: u32,
    paper_size: String,
    paper_orientation: String,
    custom_paper_width: String,
    custom_paper_height: String,
    scale_mode: String,
    custom_scale_percent: String,
    duplex_mode: String,
    collate_copies: bool,
    grayscale_bw: bool,
    print_sender: Sender<String>,
    print_receiver: Receiver<String>,
    analysis_sender: Sender<AnalysisMessage>,
    analysis_receiver: Receiver<AnalysisMessage>,
    analysis_cancel: Arc<AtomicBool>,
    analysis_progress: Option<(usize, usize)>,
    status: String,
    error: Option<String>,
}

impl Default for PdfSplitterApp {
    fn default() -> Self {
        let config = AppConfig::load();
        let (print_sender, print_receiver) = mpsc::channel();
        let (analysis_sender, analysis_receiver) = mpsc::channel();
        Self {
            source_path: None,
            pages: Vec::new(),
            selected: HashSet::new(),
            last_selected: None,
            deleted: HashSet::new(),
            undo_stack: Vec::new(),
            range_input: String::new(),
            textures: HashMap::new(),
            preview_page: None,
            preview_texture: None,
            preview_zoom: 1.0,
            detection: config.detection,
            pricing: config.pricing.clone(),
            binding_type: config.default_binding.clone(),
            zoom_level: config.zoom_level.clone(),
            view_mode: config.view_mode.clone(),
            price_editor_open: false,
            edit_mode_name: "Regular Paper".into(),
            edit_mode: PriceMode::default(),
            new_mode_name: String::new(),
            binding_editor_open: false,
            binding_edit_type: "None".into(),
            binding_edit_prices: [0.0; 5],
            bill_open: false,
            print_dialog_open: false,
            print_mode: "Both".into(),
            printers: Vec::new(),
            color_printer: String::new(),
            bw_printer: String::new(),
            copies: 1,
            paper_size: config.default_paper.clone(),
            paper_orientation: config.default_orientation.clone(),
            custom_paper_width: "8.5".into(),
            custom_paper_height: "11".into(),
            scale_mode: config.default_scale.clone(),
            custom_scale_percent: "100".into(),
            duplex_mode: "Single-sided".into(),
            collate_copies: true,
            grayscale_bw: config.grayscale_bw,
            print_sender,
            print_receiver,
            analysis_sender,
            analysis_receiver,
            analysis_cancel: Arc::new(AtomicBool::new(false)),
            analysis_progress: None,
            config,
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

    pub fn open_path(&mut self, path: PathBuf) {
        self.analysis_cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.analysis_cancel = cancel.clone();
        let (sender, receiver) = mpsc::channel();
        self.analysis_sender = sender.clone();
        self.analysis_receiver = receiver;
        self.analysis_progress = Some((0, 0));
        self.status = format!("Analyzing {} ...", path.display());
        self.error = None;

        let settings = self.detection;
        let quality = self.config.detection_quality;
        std::thread::spawn(move || {
            let result = pdf::analyze_pdf_with_progress(&path, settings, quality, &cancel, |current, total| {
                let _ = sender.send(AnalysisMessage::Progress(current, total));
            }).map_err(|err| format!("{err:#}"));
            let _ = sender.send(AnalysisMessage::Finished(path, result));
        });
    }

    fn cancel_analysis(&mut self) {
        self.analysis_cancel.store(true, Ordering::Relaxed);
        self.status = "Cancelling analysis...".into();
    }

    fn poll_analysis(&mut self) {
        while let Ok(message) = self.analysis_receiver.try_recv() {
            match message {
                AnalysisMessage::Progress(current, total) => {
                    self.analysis_progress = Some((current, total));
                    self.status = format!("Analyzing page {current}/{total}...");
                }
                AnalysisMessage::Finished(path, Ok(pages)) => {
                    let total = pages.len();
                    let color = pages.iter().filter(|page| page.is_color).count();
                    let bw = total.saturating_sub(color);
                    self.config.remember_file(&path.to_string_lossy());
                    self.source_path = Some(path);
                    self.pages = pages;
                    self.selected.clear();
                    self.last_selected = None;
                    self.deleted.clear();
                    self.undo_stack.clear();
                    self.textures.clear();
                    self.preview_page = None;
                    self.preview_texture = None;
                    self.analysis_progress = None;
                    self.status = format!("Analysis complete: {total} pages ({color} Color, {bw} B/W).");
                }
                AnalysisMessage::Finished(_, Err(message)) => {
                    self.analysis_progress = None;
                    if message.contains("cancelled") {
                        self.status = "Analysis cancelled.".into();
                    } else {
                        self.error = Some(message);
                        self.status = "Could not open PDF.".into();
                    }
                }
            }
        }
    }

    fn reanalyze(&mut self) {
        if let Some(path) = self.source_path.clone() {
            self.open_path(path);
        }
    }

    fn persist_config(&mut self) {
        self.config.detection = self.detection;
        self.config.pricing = self.pricing.clone();
        self.config.default_binding = self.binding_type.clone();
        self.config.zoom_level = self.zoom_level.clone();
        self.config.view_mode = self.view_mode.clone();
        if let Err(err) = self.config.save() {
            self.error = Some(format!("Could not save settings: {err:#}"));
        }
    }

    fn open_print_dialog(&mut self) {
        self.printers = print::list_printers();
        if self.printers.is_empty() {
            self.printers.push("Default Printer".into());
        }
        let first = self.printers[0].clone();
        if self.color_printer.is_empty() || !self.printers.contains(&self.color_printer) {
            self.color_printer = first.clone();
        }
        if self.bw_printer.is_empty() || !self.printers.contains(&self.bw_printer) {
            self.bw_printer = first;
        }
        self.paper_size = self.config.default_paper.clone();
        self.paper_orientation = self.config.default_orientation.clone();
        self.scale_mode = self.config.default_scale.clone();
        self.grayscale_bw = self.config.grayscale_bw;
        self.print_dialog_open = true;
    }

    fn start_print(&mut self) {
        let Some(source) = self.source_path.clone() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        let color_pages = self.current_indices(true);
        let bw_pages = self.current_indices(false);
        let color_rotations = self.selected_rotations(&color_pages);
        let bw_rotations = self.selected_rotations(&bw_pages);
        let mode = self.print_mode.clone();
        let color_printer = self.color_printer.clone();
        let bw_printer = self.bw_printer.clone();
        let copies = self.copies.max(1);
        let cleanup_delay = self.config.cleanup_delay_seconds;
        let paper_size = self.paper_size.clone();
        let paper_orientation = self.paper_orientation.clone();
        let custom_width = self.custom_paper_width.parse::<f64>().unwrap_or(8.5);
        let custom_height = self.custom_paper_height.parse::<f64>().unwrap_or(11.0);
        let scale_mode = self.scale_mode.clone();
        let custom_scale_percent = self.custom_scale_percent.parse::<f64>().unwrap_or(100.0);
        if !custom_scale_percent.is_finite() || custom_scale_percent <= 0.0 || custom_scale_percent > 1000.0 {
            self.error = Some("Custom scale must be between 0.01% and 1000%.".into());
            return;
        }
        let duplex_mode = self.duplex_mode.clone();
        let collate_copies = self.collate_copies;
        let grayscale_bw = self.grayscale_bw;
        let print_dpi = self.config.print_dpi;
        let sender = self.print_sender.clone();
        let paper_dimensions = match paper_size.as_str() {
            "Letter (8.5×11\")" => (8.5, 11.0),
            "Legal (8.5×14\")" => (8.5, 14.0),
            "Tabloid (11×17\")" => (11.0, 17.0),
            "A3 (297×420mm)" => (11.69, 16.54),
            "A4 (210×297mm)" => (8.27, 11.69),
            "A5 (148×210mm)" => (5.83, 8.27),
            "A6 (105×148mm)" => (4.13, 5.83),
            "B4 (257×364mm)" => (10.12, 14.33),
            "B5 (176×250mm)" => (6.93, 9.84),
            "Executive (7.25×10.5\")" => (7.25, 10.5),
            "Statement (5.5×8.5\")" => (5.5, 8.5),
            "Custom..." => (custom_width, custom_height),
            _ => (8.27, 11.69),
        };
        if !paper_dimensions.0.is_finite() || !paper_dimensions.1.is_finite()
            || paper_dimensions.0 <= 0.0 || paper_dimensions.1 <= 0.0 {
            self.error = Some("Enter valid positive custom paper dimensions in inches.".into());
            return;
        }
        let layout = pdf::PrintLayout {
            paper_width_inches: paper_dimensions.0,
            paper_height_inches: paper_dimensions.1,
            orientation: paper_orientation,
            scale_mode,
            custom_scale_percent,
        };
        self.config.default_paper = self.paper_size.clone();
        self.config.default_orientation = self.paper_orientation.clone();
        self.config.default_scale = self.scale_mode.clone();
        self.config.grayscale_bw = self.grayscale_bw;
        self.persist_config();
        self.print_dialog_open = false;
        self.status = "Preparing print job(s)...".into();

        std::thread::spawn(move || {
            let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos()).unwrap_or(0);
            let mut jobs: Vec<(String, Vec<usize>, HashMap<usize, i32>, String)> = Vec::new();
            if mode != "B/W only" && !color_pages.is_empty() {
                jobs.push(("COLOR".into(), color_pages, color_rotations, color_printer));
            }
            if mode != "Color only" && !bw_pages.is_empty() {
                jobs.push(("B/W".into(), bw_pages, bw_rotations, bw_printer));
            }

            if jobs.is_empty() {
                let _ = sender.send("No pages available for the selected print mode.".into());
                return;
            }

            let mut temporary_files = Vec::new();
            let mut messages = Vec::new();
            for (index, (kind, pages, rotations, printer_name)) in jobs.iter().enumerate() {
                let temp_path = std::env::temp_dir().join(format!(
                    "pdf-color-splitter-{timestamp}-{index}.pdf"
                ));
                match pdf::export_print_pages(&source, pages, rotations, &temp_path, &layout) {
                    Ok(()) => {
                        let queue_options = print::PrintQueueOptions {
                            paper_size: paper_size.clone(),
                            duplex_mode: duplex_mode.clone(),
                            collate: collate_copies,
                            grayscale: kind == "B/W" && grayscale_bw,
                            dpi: print_dpi,
                        };
                        match print::send_to_printer(&temp_path, printer_name, copies, &queue_options) {
                            Ok(()) => messages.push(format!("Sent {kind} to {printer_name}")),
                            Err(err) => messages.push(format!("{kind} print failed: {err:#}")),
                        }
                        temporary_files.push(temp_path);
                    }
                    Err(err) => messages.push(format!("{kind} PDF preparation failed: {err:#}")),
                }
                if index + 1 < jobs.len() {
                    std::thread::sleep(Duration::from_secs(2));
                }
            }

            if !temporary_files.is_empty() {
                std::thread::sleep(Duration::from_secs(cleanup_delay));
                for path in temporary_files {
                    let _ = std::fs::remove_file(path);
                }
            }
            let _ = sender.send(messages.join(" | "));
        });
    }

    fn show_print_dialog(&mut self, ctx: &egui::Context) {
        if !self.print_dialog_open { return; }
        let mut open = true;
        egui::Window::new("Print Settings")
            .open(&mut open)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ComboBox::from_label("What to print")
                    .selected_text(&self.print_mode)
                    .show_ui(ui, |ui| {
                        for mode in ["Both", "Color only", "B/W only"] {
                            ui.selectable_value(&mut self.print_mode, mode.into(), mode);
                        }
                    });
                ui.separator();
                egui::ComboBox::from_label("Color printer")
                    .selected_text(&self.color_printer)
                    .show_ui(ui, |ui| {
                        for printer in &self.printers {
                            ui.selectable_value(&mut self.color_printer, printer.clone(), printer);
                        }
                    });
                egui::ComboBox::from_label("B/W printer")
                    .selected_text(&self.bw_printer)
                    .show_ui(ui, |ui| {
                        for printer in &self.printers {
                            ui.selectable_value(&mut self.bw_printer, printer.clone(), printer);
                        }
                    });
                #[cfg(windows)]
                ui.horizontal(|ui| {
                    if ui.button("Color printer preferences...").clicked() {
                        if let Err(err) = print::open_printer_preferences(&self.color_printer) {
                            self.error = Some(format!("{err:#}"));
                        }
                    }
                    if ui.button("B/W printer preferences...").clicked() {
                        if let Err(err) = print::open_printer_preferences(&self.bw_printer) {
                            self.error = Some(format!("{err:#}"));
                        }
                    }
                });
                ui.add(egui::Slider::new(&mut self.copies, 1..=999).text("Copies"));
                ui.separator();
                ui.heading("Paper & orientation");
                egui::ComboBox::from_label("Paper size")
                    .selected_text(&self.paper_size)
                    .show_ui(ui, |ui| {
                        for paper in [
                            "Letter (8.5×11\")", "Legal (8.5×14\")", "Tabloid (11×17\")",
                            "A3 (297×420mm)", "A4 (210×297mm)", "A5 (148×210mm)",
                            "A6 (105×148mm)", "B4 (257×364mm)", "B5 (176×250mm)",
                            "Executive (7.25×10.5\")", "Statement (5.5×8.5\")", "Custom...",
                        ] {
                            ui.selectable_value(&mut self.paper_size, paper.into(), paper);
                        }
                    });
                egui::ComboBox::from_label("Orientation")
                    .selected_text(&self.paper_orientation)
                    .show_ui(ui, |ui| {
                        for value in ["Portrait", "Landscape", "Auto"] {
                            ui.selectable_value(&mut self.paper_orientation, value.into(), value);
                        }
                    });
                if self.paper_size == "Custom..." {
                    ui.horizontal(|ui| {
                        ui.label("Width (in)");
                        ui.text_edit_singleline(&mut self.custom_paper_width);
                        ui.label("Height (in)");
                        ui.text_edit_singleline(&mut self.custom_paper_height);
                    });
                }
                ui.separator();
                ui.heading("Scaling");
                egui::ComboBox::from_label("Scale mode")
                    .selected_text(&self.scale_mode)
                    .show_ui(ui, |ui| {
                        for value in [
                            "Fit to Page", "Actual Size (100%)", "Shrink to Fit",
                            "Fill Page (Crop)", "Custom %...",
                        ] {
                            ui.selectable_value(&mut self.scale_mode, value.into(), value);
                        }
                    });
                if self.scale_mode == "Custom %..." {
                    ui.horizontal(|ui| {
                        ui.label("Zoom (%)");
                        ui.text_edit_singleline(&mut self.custom_scale_percent);
                    });
                }
                ui.separator();
                ui.heading("Print options");
                egui::ComboBox::from_label("Duplex")
                    .selected_text(&self.duplex_mode)
                    .show_ui(ui, |ui| {
                        for value in ["Single-sided", "Long-edge flip", "Short-edge flip"] {
                            ui.selectable_value(&mut self.duplex_mode, value.into(), value);
                        }
                    });
                ui.checkbox(&mut self.grayscale_bw, "Force grayscale for B/W job");
                ui.checkbox(&mut self.collate_copies, "Collate copies");
                egui::ComboBox::from_label("Print resolution")
                    .selected_text(format!("{} DPI", self.config.print_dpi))
                    .show_ui(ui, |ui| {
                        for dpi in [150_u32, 200, 300, 400, 600] {
                            ui.selectable_value(&mut self.config.print_dpi, dpi, format!("{dpi} DPI"));
                        }
                    });
                #[cfg(windows)]
                ui.label("Windows: use the printer preferences buttons above to set driver defaults. ShellExecute printto does not expose reliable per-job DEVMODE controls, so the Duplex, collation, grayscale and DPI selections below are not forced by this app.");
                #[cfg(not(windows))]
                ui.label("Paper size, orientation and scaling are composed into a vector PDF. CUPS receives duplex, collation, grayscale and DPI options.");
                ui.horizontal(|ui| {
                    if ui.button("Print Now").clicked() {
                        self.start_print();
                    }
                    if ui.button("Cancel").clicked() {
                        self.print_dialog_open = false;
                    }
                });
            });
        if !open { self.print_dialog_open = false; }
    }

    fn open_price_editor(&mut self) {
        self.edit_mode_name = self.pricing.active_mode.clone();
        self.edit_mode = self.pricing.modes.get(&self.edit_mode_name).cloned().unwrap_or_default();
        self.price_editor_open = true;
    }

    fn open_binding_editor(&mut self) {
        self.binding_edit_type = self.binding_type.clone();
        self.binding_edit_prices = self.pricing.binding_prices
            .get(&self.binding_edit_type).copied().unwrap_or([0.0; 5]);
        self.binding_editor_open = true;
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        if self.price_editor_open {
            let mut open = true;
            egui::Window::new("Manage Price Modes").open(&mut open).resizable(false).show(ctx, |ui| {
                let names: Vec<String> = self.pricing.modes.keys().cloned().collect();
                egui::ComboBox::from_label("Mode")
                    .selected_text(&self.edit_mode_name)
                    .show_ui(ui, |ui| {
                        for name in &names {
                            if ui.selectable_label(self.edit_mode_name == *name, name).clicked() {
                                self.edit_mode_name = name.clone();
                                self.edit_mode = self.pricing.modes.get(name).cloned().unwrap_or_default();
                            }
                        }
                    });
                ui.add(egui::Slider::new(&mut self.edit_mode.color_price, 0.0..=500.0).text("Color page ₹"));
                ui.add(egui::Slider::new(&mut self.edit_mode.bw_price_first_10, 0.0..=100.0).text("B/W first 10 ₹"));
                ui.add(egui::Slider::new(&mut self.edit_mode.bw_price_after_10, 0.0..=100.0).text("B/W after 10 ₹"));
                ui.horizontal(|ui| {
                    if ui.button("Save Mode").clicked() {
                        self.pricing.modes.insert(self.edit_mode_name.clone(), self.edit_mode.clone());
                        self.pricing.active_mode = self.edit_mode_name.clone();
                        self.price_editor_open = false;
                    }
                    let built_in = ["Regular Paper", "Specialty Paper", "Photo Paper"];
                    if !built_in.contains(&self.edit_mode_name.as_str()) && ui.button("Delete Mode").clicked() {
                        self.pricing.modes.remove(&self.edit_mode_name);
                        self.pricing.active_mode = "Regular Paper".into();
                        self.edit_mode_name = self.pricing.active_mode.clone();
                        self.edit_mode = self.pricing.modes.get(&self.edit_mode_name).cloned().unwrap_or_default();
                    }
                    if ui.button("Close").clicked() {
                        self.price_editor_open = false;
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.new_mode_name);
                    if ui.button("Add Mode").clicked() {
                        let name = self.new_mode_name.trim().to_string();
                        if !name.is_empty() && !self.pricing.modes.contains_key(&name) {
                            self.pricing.modes.insert(name.clone(), self.edit_mode.clone());
                            self.edit_mode_name = name;
                            self.pricing.active_mode = self.edit_mode_name.clone();
                            self.new_mode_name.clear();
                        }
                    }
                });
            });
            if !open { self.price_editor_open = false; }
        }

        if self.binding_editor_open {
            let mut open = true;
            egui::Window::new("Binding Settings").open(&mut open).resizable(false).show(ctx, |ui| {
                let names: Vec<String> = self.pricing.binding_prices.keys().cloned().collect();
                egui::ComboBox::from_label("Binding type")
                    .selected_text(&self.binding_edit_type)
                    .show_ui(ui, |ui| {
                        for name in &names {
                            if ui.selectable_label(self.binding_edit_type == *name, name).clicked() {
                                self.binding_edit_type = name.clone();
                                self.binding_edit_prices = self.pricing.binding_prices.get(name).copied().unwrap_or([0.0; 5]);
                            }
                        }
                    });
                for (index, range) in ["1-50 pages", "51-100 pages", "101-150 pages", "151-200 pages", "201-250 pages"].iter().enumerate() {
                    ui.add(egui::Slider::new(&mut self.binding_edit_prices[index], 0.0..=10000.0).step_by(5.0).text(*range));
                }
                ui.horizontal(|ui| {
                    if ui.button("Save Binding").clicked() {
                        self.pricing.binding_prices.insert(self.binding_edit_type.clone(), self.binding_edit_prices);
                        self.binding_editor_open = false;
                    }
                    if ui.button("Close").clicked() {
                        self.binding_editor_open = false;
                    }
                });
            });
            if !open { self.binding_editor_open = false; }
        }

        if self.bill_open {
            let mut open = true;
            egui::Window::new("Detailed Bill Breakdown").open(&mut open).resizable(false).show(ctx, |ui| {
                let color = self.pages.iter().filter(|p| p.is_color && !self.deleted.contains(&p.source_index)).count();
                let bw = self.pages.iter().filter(|p| !p.is_color && !self.deleted.contains(&p.source_index)).count();
                let mode = self.pricing.modes.get(&self.pricing.active_mode).cloned().unwrap_or_default();
                let bw_first = bw.min(10);
                let bw_after = bw.saturating_sub(10);
                let binding = self.pricing.binding_cost(color + bw, &self.binding_type);
                ui.label(format!("Color pages: {color} × ₹{:.2} = ₹{:.2}", mode.color_price, color as f64 * mode.color_price));
                ui.label(format!("B/W first 10: {bw_first} × ₹{:.2} = ₹{:.2}", mode.bw_price_first_10, bw_first as f64 * mode.bw_price_first_10));
                ui.label(format!("B/W after 10: {bw_after} × ₹{:.2} = ₹{:.2}", mode.bw_price_after_10, bw_after as f64 * mode.bw_price_after_10));
                ui.label(format!("Binding ({}): ₹{binding:.2}", self.binding_type));
                ui.separator();
                ui.heading(format!("TOTAL: ₹{:.2}", self.pricing.calculate(color, bw, &self.binding_type)));
            });
            if !open { self.bill_open = false; }
        }
    }

    fn push_undo(&mut self) {
        let states = self.pages.iter().map(|page| PageState {
            source_index: page.source_index,
            is_color: page.is_color,
            manually_classified: page.manually_classified,
            rotation_degrees: page.rotation_degrees,
        }).collect();
        self.undo_stack.push(WorkspaceSnapshot {
            deleted: self.deleted.clone(),
            states,
        });
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
    }

    fn undo(&mut self) {
        if let Some(snapshot) = self.undo_stack.pop() {
            self.deleted = snapshot.deleted;
            for page in &mut self.pages {
                if let Some(state) = snapshot.states.iter().find(|s| s.source_index == page.source_index) {
                    page.is_color = state.is_color;
                    page.manually_classified = state.manually_classified;
                    page.rotation_degrees = state.rotation_degrees;
                }
            }
            self.selected.clear();
            self.status = "Last page operation undone.".into();
        } else {
            self.status = "Nothing to undo.".into();
        }
    }

    fn select_all(&mut self) {
        self.selected = self.pages.iter()
            .filter(|page| !self.deleted.contains(&page.source_index))
            .map(|page| page.source_index)
            .collect();
    }

    fn select_range(&mut self) {
        let max_page = self.pages.len();
        let input = self.range_input.replace(' ', "");
        let mut parsed = HashSet::new();
        for part in input.split(',') {
            if let Some((start, end)) = part.split_once('-') {
                if let (Ok(start), Ok(end)) = (start.parse::<usize>(), end.parse::<usize>()) {
                    for page in start..=end {
                        if (1..=max_page).contains(&page) {
                            parsed.insert(page - 1);
                        }
                    }
                }
            } else if let Ok(page) = part.parse::<usize>() {
                if (1..=max_page).contains(&page) {
                    parsed.insert(page - 1);
                }
            }
        }
        self.selected.extend(parsed.into_iter().filter(|index| !self.deleted.contains(index)));
        self.status = format!("{} page(s) selected by range.", self.selected.len());
    }

    fn delete_selected(&mut self) {
        if self.selected.is_empty() {
            self.status = "Select pages to delete first.".into();
            return;
        }
        self.push_undo();
        let count = self.selected.len();
        self.deleted.extend(self.selected.drain());
        self.status = format!("{count} page(s) marked for deletion. Save to apply.");
    }

    fn swap_panels(&mut self) {
        self.push_undo();
        for page in &mut self.pages {
            if !self.deleted.contains(&page.source_index) {
                page.is_color = !page.is_color;
                page.manually_classified = true;
            }
        }
        self.status = "Color and B/W page groups swapped.".into();
    }

    fn rotate_selected(&mut self, degrees: i32) {
        if self.selected.is_empty() {
            self.status = "Select pages to rotate first.".into();
            return;
        }
        self.push_undo();
        for page in &mut self.pages {
            if self.selected.contains(&page.source_index) {
                page.rotation_degrees = (page.rotation_degrees + degrees).rem_euclid(360);
            }
        }
        self.status = format!("Rotated {} selected page(s).", self.selected.len());
    }

    fn reset_selected_rotation(&mut self) {
        if self.selected.is_empty() {
            self.status = "Select pages first.".into();
            return;
        }
        self.push_undo();
        for page in &mut self.pages {
            if self.selected.contains(&page.source_index) {
                page.rotation_degrees = 0;
            }
        }
        self.status = "Selected page rotations reset.".into();
    }

    fn selected_rotations(&self, indices: &[usize]) -> HashMap<usize, i32> {
        self.pages.iter()
            .filter(|page| indices.contains(&page.source_index))
            .map(|page| (page.source_index, page.rotation_degrees))
            .collect()
    }

    fn reclassify_selected(&mut self, color: bool) {
        if !self.selected.is_empty() {
            self.push_undo();
        }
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
            .filter(|page| page.is_color == color && !self.deleted.contains(&page.source_index))
            .map(|page| page.source_index)
            .collect()
    }

    fn save_category(&mut self, color: bool) {
        let Some(source) = self.source_path.clone() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        let indices = self.current_indices(color);
        let rotations = self.selected_rotations(&indices);
        let suffix = if color { "color" } else { "bw" };
        let default_name = format!("{}_{}.pdf", file_stem(&source), suffix);
        if let Some(output) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_file_name(&default_name)
            .save_file()
        {
            self.export_to(&source, &indices, &rotations, &output);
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
            let color_rotations = self.selected_rotations(&color);
            let bw_rotations = self.selected_rotations(&bw);
            let mut messages = Vec::new();

            if !color.is_empty() {
                match pdf::export_pages(&source, &color, &color_rotations, &color_path) {
                    Ok(()) => messages.push(format!("Color: {}", color_path.display())),
                    Err(err) => messages.push(format!("Color export failed: {err:#}")),
                }
            } else {
                messages.push("No Color pages to save".into());
            }

            if !bw.is_empty() {
                match pdf::export_pages(&source, &bw, &bw_rotations, &bw_path) {
                    Ok(()) => messages.push(format!("B/W: {}", bw_path.display())),
                    Err(err) => messages.push(format!("B/W export failed: {err:#}")),
                }
            } else {
                messages.push("No B/W pages to save".into());
            }
            self.status = messages.join(" | ");
        }
    }

    fn export_to(&mut self, source: &Path, indices: &[usize], rotations: &HashMap<usize, i32>, output: &Path) {
        match pdf::export_pages(source, indices, rotations, output) {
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
        last_selected: &mut Option<usize>,
        textures: &mut HashMap<usize, egui::TextureHandle>,
        color: bool,
        deleted: &HashSet<usize>,
        preview_page: &mut Option<usize>,
        zoom_level: &str,
        view_mode: &str,
    ) {
        let title = if color { "COLOR PAGES" } else { "BLACK & WHITE PAGES" };
        let visible: Vec<&PageInfo> = pages.iter()
            .filter(|page| page.is_color == color && !deleted.contains(&page.source_index))
            .collect();
        let count = visible.len();
        let (thumb_width, thumb_height, grid_columns) = match zoom_level {
            "XS" => (90.0, 120.0, 4),
            "S" => (120.0, 160.0, 3),
            "L" => (200.0, 265.0, 2),
            "XL" => (260.0, 345.0, 2),
            _ => (150.0, 200.0, 3),
        };
        let columns = if view_mode == "List" { 1 } else { grid_columns };

        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading(title);
                ui.label(format!("({count})"));
            });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new(("page-grid", color))
                    .num_columns(columns)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        for (position, page) in visible.iter().enumerate() {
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

                            ui.vertical(|ui| {
                                let image_response = ui.add(
                                    egui::Image::new((texture.id(), egui::vec2(thumb_width, thumb_height)))
                                        .sense(egui::Sense::click()),
                                );
                                let text_response = ui.selectable_label(
                                    selected.contains(&page.source_index),
                                    format!(
                                        "Page {}\nC:{:.1}% I:{:.1}%{}{}",
                                        page.source_index + 1,
                                        page.color_percent,
                                        page.ink_percent,
                                        if page.manually_classified { " Manual" } else { "" },
                                        if page.rotation_degrees != 0 { " Rotated" } else { "" },
                                    ),
                                );
                                if image_response.double_clicked() || text_response.double_clicked() {
                                    *preview_page = Some(page.source_index);
                                } else if image_response.clicked() || text_response.clicked() {
                                    let (ctrl, shift) = ctx.input(|input| (input.modifiers.ctrl, input.modifiers.shift));
                                    if shift {
                                        let anchor = (*last_selected).unwrap_or(page.source_index);
                                        let start = anchor.min(page.source_index);
                                        let end = anchor.max(page.source_index);
                                        for candidate in visible.iter().filter(|candidate| {
                                            (start..=end).contains(&candidate.source_index)
                                        }) {
                                            selected.insert(candidate.source_index);
                                        }
                                    } else if ctrl {
                                        if !selected.insert(page.source_index) {
                                            selected.remove(&page.source_index);
                                        }
                                    } else {
                                        selected.clear();
                                        selected.insert(page.source_index);
                                    }
                                    *last_selected = Some(page.source_index);
                                }
                            });
                            if (position + 1) % columns == 0 {
                                ui.end_row();
                            }
                        }
                        if count == 0 {
                            ui.label("No pages in this panel.");
                        }
                    });
            });
        });
    }

    fn show_preview(&mut self, ctx: &egui::Context) {
        let Some(index) = self.preview_page else { return; };
        let needs_render = self.preview_texture.as_ref().map(|(page, _)| *page) != Some(index);
        if needs_render {
            if let Some(path) = self.source_path.clone() {
                match pdf::render_page_preview(&path, index, (1000.0 * self.config.preview_quality).round() as i32) {
                    Ok(rgb) => {
                        let rgba = image::DynamicImage::ImageRgb8(rgb).to_rgba8();
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        );
                        self.preview_texture = Some((
                            index,
                            ctx.load_texture(format!("full-page-{index}"), image, egui::TextureOptions::LINEAR),
                        ));
                    }
                    Err(err) => {
                        self.error = Some(format!("Preview failed: {err:#}"));
                        self.preview_page = None;
                        return;
                    }
                }
            }
        }

        let mut open = true;
        egui::Window::new(format!("Page {} Preview", index + 1))
            .open(&mut open)
            .resizable(true)
            .default_size([820.0, 900.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Zoom");
                    ui.add(egui::Slider::new(&mut self.preview_zoom, 0.5..=2.0));
                    if ui.button("Previous").clicked() && index > 0 {
                        self.preview_page = Some(index - 1);
                    }
                    if ui.button("Next").clicked() && index + 1 < self.pages.len() {
                        self.preview_page = Some(index + 1);
                    }
                });
                if let Some((_, texture)) = &self.preview_texture {
                    let size = texture.size_vec2() * self.preview_zoom;
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui.image((texture.id(), size));
                    });
                }
            });
        if !open {
            self.preview_page = None;
        }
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
        let (ctrl_o, ctrl_s, ctrl_shift_s, ctrl_z, ctrl_r, ctrl_p, delete, select_all, move_selected, escape, space) =
            ctx.input(|input| (
                input.modifiers.ctrl && input.key_pressed(egui::Key::O),
                input.modifiers.ctrl && input.key_pressed(egui::Key::S) && !input.modifiers.shift,
                input.modifiers.ctrl && input.modifiers.shift && input.key_pressed(egui::Key::S),
                input.modifiers.ctrl && input.key_pressed(egui::Key::Z),
                input.modifiers.ctrl && input.key_pressed(egui::Key::R),
                input.modifiers.ctrl && input.key_pressed(egui::Key::P),
                input.key_pressed(egui::Key::Delete),
                input.key_pressed(egui::Key::A) && !input.modifiers.ctrl,
                input.key_pressed(egui::Key::M),
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::Space),
            ));
        if ctrl_o { self.open_dialog(); }
        if ctrl_s { self.save_category(true); }
        if ctrl_shift_s { self.save_category(false); }
        if ctrl_z { self.undo(); }
        if ctrl_r { self.rotate_selected(90); }
        if ctrl_p { self.open_print_dialog(); }
        if delete { self.delete_selected(); }
        if select_all { self.select_all(); }
        if escape { self.selected.clear(); }
        if move_selected && !self.selected.is_empty() {
            let selected_color = self.pages.iter()
                .filter(|page| self.selected.contains(&page.source_index))
                .all(|page| page.is_color);
            let selected_bw = self.pages.iter()
                .filter(|page| self.selected.contains(&page.source_index))
                .all(|page| !page.is_color);
            if selected_color { self.reclassify_selected(false); }
            else if selected_bw { self.reclassify_selected(true); }
        }
        if space {
            self.preview_page = self.selected.iter().next().copied();
        }

        self.poll_analysis();
        if let Ok(message) = self.print_receiver.try_recv() {
            self.status = message;
        }
        let dropped_files = ctx.input(|input| input.raw.dropped_files.clone());
        for file in dropped_files {
            if let Some(path) = file.path {
                if path.extension().and_then(|ext| ext.to_str()).map(|ext| ext.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
                    self.open_path(path);
                }
            }
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open PDF").clicked() {
                    self.open_dialog();
                }
                if self.analysis_progress.is_some() && ui.button("Cancel Analysis").clicked() {
                    self.cancel_analysis();
                }
                if ui.button("Print").clicked() {
                    self.open_print_dialog();
                }
                egui::ComboBox::from_label("Recent")
                    .selected_text("Recent files")
                    .show_ui(ui, |ui| {
                        for path in self.config.recent_files.clone() {
                            if ui.selectable_label(false, &path).clicked() {
                                self.open_path(PathBuf::from(path));
                            }
                        }
                    });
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
                if ui.button("Manage Prices").clicked() {
                    self.open_price_editor();
                }
                if ui.button("Binding Prices").clicked() {
                    self.open_binding_editor();
                }
                if ui.button("Bill").clicked() {
                    self.bill_open = true;
                }
                egui::ComboBox::from_label("View")
                    .selected_text(&self.view_mode)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.view_mode, "Grid".into(), "Grid");
                        ui.selectable_value(&mut self.view_mode, "List".into(), "List");
                    });
                egui::ComboBox::from_label("Zoom")
                    .selected_text(&self.zoom_level)
                    .show_ui(ui, |ui| {
                        for level in ["XS", "S", "M", "L", "XL"] {
                            ui.selectable_value(&mut self.zoom_level, level.into(), level);
                        }
                    });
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
                if let Some((current, total)) = self.analysis_progress {
                    let fraction = if total == 0 { 0.0 } else { current as f32 / total as f32 };
                    ui.add(egui::ProgressBar::new(fraction).text(format!("{current}/{total}")));
                }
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

            let visible_count = self.pages.iter().filter(|p| !self.deleted.contains(&p.source_index)).count();
            let color_count = self.pages.iter().filter(|p| p.is_color && !self.deleted.contains(&p.source_index)).count();
            let bw_count = visible_count.saturating_sub(color_count);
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
                if ui.button("Select All").clicked() {
                    self.select_all();
                }
                if ui.button("Undo").clicked() {
                    self.undo();
                }
                if ui.button("Delete Selected").clicked() {
                    self.delete_selected();
                }
                if ui.button("Swap Panels").clicked() {
                    self.swap_panels();
                }
                if ui.button("Rotate 90°").clicked() {
                    self.rotate_selected(90);
                }
                if ui.button("Reset Rotation").clicked() {
                    self.reset_selected_rotation();
                }
                if ui.button("Clear Selection").clicked() {
                    self.selected.clear();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Page range:");
                ui.add(egui::TextEdit::singleline(&mut self.range_input).desired_width(180.0).hint_text("1-5, 10, 20-25"));
                if ui.button("Select Range").clicked() {
                    self.select_range();
                }
            });

            ui.separator();
            ui.columns(2, |columns| {
                Self::render_page_panel(
                    ctx, &mut columns[0], &self.pages, &mut self.selected, &mut self.last_selected, &mut self.textures, true, &self.deleted, &mut self.preview_page, &self.zoom_level, &self.view_mode,
                );
                Self::render_page_panel(
                    ctx, &mut columns[1], &self.pages, &mut self.selected, &mut self.last_selected, &mut self.textures, false, &self.deleted, &mut self.preview_page, &self.zoom_level, &self.view_mode,
                );
            });

            ui.separator();
            ui.horizontal(|ui| {
                egui::ComboBox::from_label("Price mode")
                    .selected_text(&self.pricing.active_mode)
                    .show_ui(ui, |ui| {
                        for name in self.pricing.modes.keys() {
                            ui.selectable_value(&mut self.pricing.active_mode, name.clone(), name);
                        }
                    });
                egui::ComboBox::from_label("Binding")
                    .selected_text(&self.binding_type)
                    .show_ui(ui, |ui| {
                        for name in self.pricing.binding_prices.keys() {
                            ui.selectable_value(&mut self.binding_type, name.clone(), name);
                        }
                    });
                let estimate = self.pricing.calculate(color_count, bw_count, &self.binding_type);
                ui.label(format!("Estimated total: ₹{estimate:.2}"));
            });
        });
        self.show_preview(ctx);
        self.show_dialogs(ctx);
        self.show_print_dialog(ctx);
    }
}


impl Drop for PdfSplitterApp {
    fn drop(&mut self) {
        self.config.detection = self.detection;
        self.config.pricing = self.pricing.clone();
        self.config.default_binding = self.binding_type.clone();
        self.config.zoom_level = self.zoom_level.clone();
        self.config.view_mode = self.view_mode.clone();
        let _ = self.config.save();
    }
}
