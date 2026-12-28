use crate::config::AppConfig;
use crate::detection::DetectionSettings;
use crate::page_ranges::{parse_ranges, ranges_str};
use crate::pdf::{self, PageInfo};
use crate::pricing::{PriceMode, PricingSettings};
use crate::print;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
struct PageState {
    source_index: usize,
    is_color: bool,
    manually_classified: bool,
    rotation_degrees: i32,
}

#[derive(Clone)]
struct WorkspaceSnapshot {
    deleted: HashSet<usize>,
    states: Vec<PageState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Print,
    Performance,
    Defaults,
    Pricing,
}

struct SettingsSnapshot {
    config: AppConfig,
    pricing: PricingSettings,
    detection: DetectionSettings,
    binding_type: String,
}

// UI design guidance adapted from Unslop by Damir Sokolovsky (CC BY 4.0): https://github.com/heydamir/unslop
#[derive(Clone, Copy)]
struct UiPalette {
    panel: egui::Color32,
    surface: egui::Color32,
    canvas: egui::Color32,
    border: egui::Color32,
    text: egui::Color32,
    muted: egui::Color32,
    selection: egui::Color32,
    control: egui::Color32,
    control_hover: egui::Color32,
    control_active: egui::Color32,
    metric_background: egui::Color32,
    toolbar: egui::Color32,
    detection_toolbar: egui::Color32,
}

impl UiPalette {
    fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                panel: egui::Color32::from_rgb(29, 32, 38),
                surface: egui::Color32::from_rgb(38, 42, 50),
                canvas: egui::Color32::from_rgb(23, 26, 32),
                border: egui::Color32::from_rgb(65, 72, 83),
                text: egui::Color32::from_rgb(235, 237, 241),
                muted: egui::Color32::from_rgb(164, 173, 186),
                selection: egui::Color32::from_rgb(44, 67, 94),
                control: egui::Color32::from_rgb(48, 52, 60),
                control_hover: egui::Color32::from_rgb(65, 70, 80),
                control_active: egui::Color32::from_rgb(75, 82, 94),
                metric_background: egui::Color32::from_rgb(57, 63, 73),
                toolbar: egui::Color32::from_rgb(25, 28, 34),
                detection_toolbar: egui::Color32::from_rgb(38, 42, 50),
            }
        } else {
            Self {
                panel: egui::Color32::from_rgb(242, 239, 232),
                surface: egui::Color32::from_rgb(255, 254, 250),
                canvas: egui::Color32::from_rgb(231, 226, 216),
                border: egui::Color32::from_rgb(211, 203, 190),
                text: egui::Color32::from_rgb(39, 38, 35),
                muted: egui::Color32::from_rgb(102, 97, 88),
                selection: egui::Color32::from_rgb(218, 232, 249),
                control: egui::Color32::from_rgb(232, 228, 219),
                control_hover: egui::Color32::from_rgb(220, 215, 204),
                control_active: egui::Color32::from_rgb(205, 216, 232),
                metric_background: egui::Color32::from_rgb(238, 233, 223),
                toolbar: egui::Color32::from_rgb(35, 38, 43),
                detection_toolbar: egui::Color32::from_rgb(237, 233, 224),
            }
        }
    }
}

#[derive(Clone, Default)]
struct DocumentTab {
    id: usize,
    source_path: Option<PathBuf>,
    password: Option<String>,
    pages: Vec<PageInfo>,
    selected: HashSet<usize>,
    last_selected: [Option<usize>; 2],
    deleted: HashSet<usize>,
    undo_stack: Vec<WorkspaceSnapshot>,
    range_input: [String; 2],
    error: Option<String>,
}

enum AnalysisMessage {
    Progress(usize, usize, usize),
    PasswordRequired(usize, PathBuf),
    Finished(
        usize,
        PathBuf,
        Option<String>,
        Result<Vec<PageInfo>, String>,
    ),
}

#[derive(Clone, Copy)]
enum PageContextAction {
    Move(usize, bool),
    Rotate(usize, i32),
    ResetRotation(usize),
    Delete(usize),
    Preview(usize),
    SelectAll(bool),
    DeselectAll(bool),
}

pub struct PdfSplitterApp {
    tabs: Vec<DocumentTab>,
    active_tab: usize,
    next_tab_id: usize,
    close_confirmation: Option<usize>,
    exit_confirmation_open: bool,
    allow_exit_close: bool,
    source_path: Option<PathBuf>,
    pdf_password: Option<String>,
    password_prompt: Option<(usize, PathBuf)>,
    password_input: String,
    pages: Vec<PageInfo>,
    selected: HashSet<usize>,
    last_selected: [Option<usize>; 2],
    deleted: HashSet<usize>,
    undo_stack: Vec<WorkspaceSnapshot>,
    range_input: [String; 2],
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
    new_binding_type: String,
    settings_tab: SettingsTab,
    settings_snapshot: Option<SettingsSnapshot>,
    bill_open: bool,
    delete_confirmation_open: bool,
    settings_open: bool,
    help_open: bool,
    jump_input: String,
    jump_target: Option<usize>,
    dragging_page: Option<(usize, bool)>,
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
    analysis_cancels: HashMap<usize, Arc<AtomicBool>>,
    analysis_progress: Option<(usize, usize)>,
    analysis_progress_by_tab: HashMap<usize, (usize, usize)>,
    status: String,
    error: Option<String>,
}

impl Default for PdfSplitterApp {
    fn default() -> Self {
        let config = AppConfig::load();
        let (print_sender, print_receiver) = mpsc::channel();
        let (analysis_sender, analysis_receiver) = mpsc::channel();
        Self {
            tabs: vec![DocumentTab {
                id: 0,
                ..DocumentTab::default()
            }],
            active_tab: 0,
            next_tab_id: 1,
            close_confirmation: None,
            exit_confirmation_open: false,
            allow_exit_close: false,
            source_path: None,
            pdf_password: None,
            password_prompt: None,
            password_input: String::new(),
            pages: Vec::new(),
            selected: HashSet::new(),
            last_selected: [None, None],
            deleted: HashSet::new(),
            undo_stack: Vec::new(),
            range_input: [String::new(), String::new()],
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
            new_binding_type: String::new(),
            settings_tab: SettingsTab::Print,
            settings_snapshot: None,
            bill_open: false,
            delete_confirmation_open: false,
            settings_open: false,
            help_open: false,
            jump_input: String::new(),
            jump_target: None,
            dragging_page: None,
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
            analysis_cancels: HashMap::new(),
            analysis_progress: None,
            analysis_progress_by_tab: HashMap::new(),
            config,
            status: "Open a PDF to begin.".into(),
            error: None,
        }
    }
}

impl PdfSplitterApp {
    fn sync_active_tab(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.source_path = self.source_path.clone();
            tab.password = self.pdf_password.clone();
            tab.pages = self.pages.clone();
            tab.selected = self.selected.clone();
            tab.last_selected = self.last_selected;
            tab.deleted = self.deleted.clone();
            tab.undo_stack = self.undo_stack.clone();
            tab.range_input = self.range_input.clone();
            tab.error = self.error.clone();
        }
    }

    fn active_tab_id(&self) -> usize {
        self.tabs
            .get(self.active_tab)
            .map(|tab| tab.id)
            .unwrap_or(0)
    }

    fn switch_tab(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.active_tab {
            return;
        }
        self.sync_active_tab();
        self.active_tab = index;
        let tab = self.tabs[index].clone();
        self.source_path = tab.source_path;
        self.pdf_password = tab.password;
        self.pages = tab.pages;
        self.selected = tab.selected;
        self.last_selected = tab.last_selected;
        self.deleted = tab.deleted;
        self.undo_stack = tab.undo_stack;
        self.range_input = tab.range_input;
        self.error = tab.error;
        self.textures.clear();
        self.preview_page = None;
        self.preview_texture = None;
        let tab_id = self.active_tab_id();
        self.analysis_progress = self.analysis_progress_by_tab.get(&tab_id).copied();
        self.status = self
            .source_path
            .as_ref()
            .map(|path| format!("Open: {}", path.display()))
            .unwrap_or_else(|| "Open a PDF to begin.".into());
    }

    fn add_tab(&mut self) {
        let is_loading = self.analysis_cancels.contains_key(&self.active_tab_id());
        let password_pending = self
            .password_prompt
            .as_ref()
            .map(|(tab_id, _)| *tab_id == self.active_tab_id())
            .unwrap_or(false);
        if self.source_path.is_none() && self.pages.is_empty() && !is_loading && !password_pending {
            return;
        }
        self.sync_active_tab();
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(DocumentTab {
            id,
            ..DocumentTab::default()
        });
        self.switch_tab(self.tabs.len() - 1);
        self.status = "New document tab.".into();
    }

    fn remove_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.sync_active_tab();
        let removed = self.tabs.remove(index);
        if self.password_prompt.as_ref().map(|(tab_id, _)| *tab_id) == Some(removed.id) {
            self.password_prompt = None;
            self.password_input.clear();
        }
        if let Some(cancel) = self.analysis_cancels.remove(&removed.id) {
            cancel.store(true, Ordering::Relaxed);
        }
        self.analysis_progress_by_tab.remove(&removed.id);
        if self.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            self.tabs.push(DocumentTab {
                id,
                ..DocumentTab::default()
            });
        }
        if self.active_tab == index {
            self.active_tab = index.min(self.tabs.len() - 1);
        } else if self.active_tab > index {
            self.active_tab -= 1;
        }
        {
            let tab = self.tabs[self.active_tab].clone();
            self.source_path = tab.source_path;
            self.pdf_password = tab.password;
            self.pages = tab.pages;
            self.selected = tab.selected;
            self.last_selected = tab.last_selected;
            self.deleted = tab.deleted;
            self.undo_stack = tab.undo_stack;
            self.range_input = tab.range_input;
            self.error = tab.error;
            self.textures.clear();
            self.preview_page = None;
            self.preview_texture = None;
            let tab_id = self.active_tab_id();
            self.analysis_progress = self.analysis_progress_by_tab.get(&tab_id).copied();
        }
    }

    fn request_close_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.close_confirmation = Some(index);
        }
    }

    fn open_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    pub fn open_path(&mut self, path: PathBuf) {
        let is_pdf = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.eq_ignore_ascii_case("pdf"))
            .unwrap_or(false);
        if !path.is_file() || !is_pdf {
            self.error = Some(format!("Cannot open PDF file: {}", path.display()));
            self.status = "The selected file does not exist or is not a PDF.".into();
            return;
        }
        if self.source_path.is_some()
            || !self.pages.is_empty()
            || self.analysis_cancels.contains_key(&self.active_tab_id())
            || self.password_prompt.as_ref().map(|(tab_id, _)| *tab_id)
                == Some(self.active_tab_id())
        {
            self.add_tab();
        }
        self.password_prompt = None;
        self.pdf_password = None;
        let tab_id = self.active_tab_id();
        self.start_analysis(path, None, tab_id);
    }

    fn start_analysis(&mut self, path: PathBuf, password: Option<String>, tab_id: usize) {
        self.sync_active_tab();
        if let Some(previous) = self.analysis_cancels.remove(&tab_id) {
            previous.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.analysis_cancels.insert(tab_id, cancel.clone());
        let sender = self.analysis_sender.clone();
        if tab_id == self.active_tab_id() {
            self.analysis_progress = Some((0, 0));
        }
        self.analysis_progress_by_tab.insert(tab_id, (0, 0));
        self.status = format!("Analyzing {} ...", path.display());
        self.error = None;

        let settings = self.detection;
        let quality = self.config.detection_quality;
        std::thread::spawn(move || {
            let result = pdf::analyze_pdf_with_progress(
                &path,
                settings,
                quality,
                password.as_deref(),
                &cancel,
                |current, total| {
                    let _ = sender.send(AnalysisMessage::Progress(tab_id, current, total));
                },
            );
            match result {
                Err(err) if pdf::is_password_error(&err) => {
                    let _ = sender.send(AnalysisMessage::PasswordRequired(tab_id, path));
                }
                result => {
                    let _ = sender.send(AnalysisMessage::Finished(
                        tab_id,
                        path,
                        password,
                        result.map_err(|err| format!("{err:#}")),
                    ));
                }
            }
        });
    }

    fn cancel_analysis(&mut self) {
        if let Some(cancel) = self.analysis_cancels.get(&self.active_tab_id()) {
            cancel.store(true, Ordering::Relaxed);
            self.status = "Cancelling analysis...".into();
        } else {
            self.status = "No analysis is running in this tab.".into();
        }
    }

    fn poll_analysis(&mut self) {
        while let Ok(message) = self.analysis_receiver.try_recv() {
            match message {
                AnalysisMessage::Progress(tab_index, current, total) => {
                    self.analysis_progress_by_tab
                        .insert(tab_index, (current, total));
                    if tab_index == self.active_tab_id() {
                        self.analysis_progress = Some((current, total));
                        self.status = format!("Analyzing page {current}/{total}...");
                    }
                }
                AnalysisMessage::PasswordRequired(tab_id, path) => {
                    self.analysis_cancels.remove(&tab_id);
                    self.analysis_progress_by_tab.remove(&tab_id);
                    if tab_id == self.active_tab_id() {
                        self.analysis_progress = None;
                    }
                    if self.tabs.iter().any(|tab| tab.id == tab_id) {
                        self.password_input.clear();
                        self.password_prompt = Some((tab_id, path));
                        if tab_id == self.active_tab_id() {
                            self.status = "This PDF requires a password.".into();
                        }
                    }
                }
                AnalysisMessage::Finished(tab_index, path, password, Ok(pages)) => {
                    self.analysis_cancels.remove(&tab_index);
                    let total = pages.len();
                    let color = pages.iter().filter(|page| page.is_color).count();
                    let bw = total.saturating_sub(color);
                    self.config.remember_file(&path.to_string_lossy());
                    self.persist_config();
                    self.analysis_progress_by_tab.remove(&tab_index);
                    let target_index = self.tabs.iter().position(|tab| tab.id == tab_index);
                    if let Some(tab) = target_index.and_then(|index| self.tabs.get_mut(index)) {
                        tab.source_path = Some(path.clone());
                        tab.password = password.clone();
                        tab.pages = pages.clone();
                        tab.selected.clear();
                        tab.last_selected = [None, None];
                        tab.deleted.clear();
                        tab.undo_stack.clear();
                        tab.error = None;
                    }
                    if tab_index == self.active_tab_id() {
                        self.source_path = Some(path);
                        self.pdf_password = password;
                        self.pages = pages;
                        self.selected.clear();
                        self.last_selected = [None, None];
                        self.deleted.clear();
                        self.undo_stack.clear();
                        self.textures.clear();
                        self.preview_page = None;
                        self.preview_texture = None;
                        self.analysis_progress = None;
                        self.status =
                            format!("Analysis complete: {total} pages ({color} Color, {bw} B/W).");
                        self.sync_active_tab();
                    }
                }
                AnalysisMessage::Finished(tab_index, _, _, Err(message)) => {
                    self.analysis_cancels.remove(&tab_index);
                    self.analysis_progress_by_tab.remove(&tab_index);
                    let target_index = self.tabs.iter().position(|tab| tab.id == tab_index);
                    if let Some(tab) = target_index.and_then(|index| self.tabs.get_mut(index)) {
                        tab.error = if message.contains("cancelled") {
                            None
                        } else {
                            Some(message.clone())
                        };
                    }
                    if tab_index == self.active_tab_id() {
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
    }

    fn reanalyze(&mut self) {
        if let Some(path) = self.source_path.clone() {
            self.start_analysis(path, self.pdf_password.clone(), self.active_tab_id());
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

    fn open_settings(&mut self) {
        if !self.settings_open {
            self.settings_snapshot = Some(SettingsSnapshot {
                config: self.config.clone(),
                pricing: self.pricing.clone(),
                detection: self.detection,
                binding_type: self.binding_type.clone(),
            });
        }
        self.settings_open = true;
    }

    fn cancel_settings(&mut self) {
        if let Some(snapshot) = self.settings_snapshot.take() {
            self.config = snapshot.config;
            self.pricing = snapshot.pricing;
            self.detection = snapshot.detection;
            self.binding_type = snapshot.binding_type;
            self.zoom_level = self.config.zoom_level.clone();
            self.view_mode = self.config.view_mode.clone();
        }
        self.settings_open = false;
    }

    fn open_print_dialog(&mut self) {
        if self.source_path.is_none() {
            self.status = "Open a PDF first.".into();
            return;
        }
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
        if !custom_scale_percent.is_finite()
            || custom_scale_percent <= 0.0
            || custom_scale_percent > 1000.0
        {
            self.error = Some("Custom scale must be between 0.01% and 1000%.".into());
            return;
        }
        let duplex_mode = self.duplex_mode.clone();
        let collate_copies = self.collate_copies;
        let grayscale_bw = self.grayscale_bw;
        let print_dpi = self.config.print_dpi;
        let password = self.pdf_password.clone();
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
        if !paper_dimensions.0.is_finite()
            || !paper_dimensions.1.is_finite()
            || paper_dimensions.0 <= 0.0
            || paper_dimensions.1 <= 0.0
        {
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
        if self.config.auto_save_settings {
            self.config.default_paper = self.paper_size.clone();
            self.config.default_orientation = self.paper_orientation.clone();
            self.config.default_scale = self.scale_mode.clone();
            self.config.grayscale_bw = self.grayscale_bw;
            self.persist_config();
        }
        self.print_dialog_open = false;
        self.status = "Preparing print job(s)...".into();

        std::thread::spawn(move || {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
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
                let temp_path = std::env::temp_dir()
                    .join(format!("pdf-color-splitter-{timestamp}-{index}.pdf"));
                match pdf::export_print_pages(
                    &source,
                    pages,
                    rotations,
                    &temp_path,
                    &layout,
                    password.as_deref(),
                ) {
                    Ok(()) => {
                        let queue_options = print::PrintQueueOptions {
                            paper_size: paper_size.clone(),
                            duplex_mode: duplex_mode.clone(),
                            collate: collate_copies,
                            grayscale: kind == "B/W" && grayscale_bw,
                            dpi: print_dpi,
                        };
                        match print::send_to_printer(
                            &temp_path,
                            printer_name,
                            copies,
                            &queue_options,
                        ) {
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
        if !self.print_dialog_open {
            return;
        }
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
                egui::ComboBox::from_label("Binding type")
                    .selected_text(&self.binding_type)
                    .show_ui(ui, |ui| {
                        for name in self.pricing.binding_prices.keys() {
                            ui.selectable_value(&mut self.binding_type, name.clone(), name);
                        }
                    });
                let total_pages = self.current_indices(true).len() + self.current_indices(false).len();
                let binding_cost = self.pricing.binding_cost(total_pages, &self.binding_type);
                ui.horizontal(|ui| {
                    ui.label(format!("Binding estimate: ₹{binding_cost:.2}"));
                    if ui.button("Edit binding prices...").clicked() {
                        self.open_binding_editor();
                    }
                });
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
        if !open {
            self.print_dialog_open = false;
        }
    }

    fn open_price_editor(&mut self) {
        self.edit_mode_name = self.pricing.active_mode.clone();
        self.edit_mode = self
            .pricing
            .modes
            .get(&self.edit_mode_name)
            .cloned()
            .unwrap_or_default();
        self.price_editor_open = true;
    }

    fn open_binding_editor(&mut self) {
        self.binding_edit_type = self.binding_type.clone();
        self.binding_edit_prices = self
            .pricing
            .binding_prices
            .get(&self.binding_edit_type)
            .copied()
            .unwrap_or([0.0; 5]);
        self.binding_editor_open = true;
    }

    fn bill_page_detail(ui: &mut egui::Ui, indices: &[usize]) {
        let ranges = ranges_str(indices.iter().copied());
        ui.add_sized(
            [240.0, 18.0],
            egui::Label::new(
                egui::RichText::new(format!("Pages: {ranges}"))
                    .small()
                    .weak(),
            )
            .truncate(),
        )
        .on_hover_text(format!("Pages: {ranges}"));
        ui.label("");
        ui.label("");
        ui.label("");
        ui.end_row();
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        if self.price_editor_open {
            let mut open = true;
            egui::Window::new("Manage Price Modes")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    let names: Vec<String> = self.pricing.modes.keys().cloned().collect();
                    egui::ComboBox::from_label("Mode")
                        .selected_text(&self.edit_mode_name)
                        .show_ui(ui, |ui| {
                            for name in &names {
                                if ui
                                    .selectable_label(self.edit_mode_name == *name, name)
                                    .clicked()
                                {
                                    self.edit_mode_name = name.clone();
                                    self.edit_mode =
                                        self.pricing.modes.get(name).cloned().unwrap_or_default();
                                }
                            }
                        });
                    ui.add(
                        egui::Slider::new(&mut self.edit_mode.color_price, 0.0..=500.0)
                            .text("Color page ₹"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.edit_mode.bw_price_first_10, 0.0..=100.0)
                            .text("B/W first 10 ₹"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.edit_mode.bw_price_after_10, 0.0..=100.0)
                            .text("B/W after 10 ₹"),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Rename to (optional)");
                        ui.text_edit_singleline(&mut self.new_mode_name);
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Save Mode").clicked() {
                            let new_name = if self.new_mode_name.trim().is_empty() {
                                self.edit_mode_name.clone()
                            } else {
                                self.new_mode_name.trim().to_string()
                            };
                            if new_name != self.edit_mode_name
                                && self.pricing.modes.contains_key(&new_name)
                            {
                                self.error =
                                    Some(format!("Pricing mode '{new_name}' already exists."));
                            } else {
                                self.pricing.modes.remove(&self.edit_mode_name);
                                self.pricing
                                    .modes
                                    .insert(new_name.clone(), self.edit_mode.clone());
                                self.edit_mode_name = new_name.clone();
                                self.pricing.active_mode = new_name;
                                self.new_mode_name.clear();
                                self.price_editor_open = false;
                                self.persist_config();
                            }
                        }
                        if self.pricing.modes.len() > 1 && ui.button("Delete Mode").clicked() {
                            self.pricing.modes.remove(&self.edit_mode_name);
                            self.pricing.active_mode = self
                                .pricing
                                .modes
                                .keys()
                                .next()
                                .cloned()
                                .unwrap_or_else(|| "Regular Paper".into());
                            self.edit_mode_name = self.pricing.active_mode.clone();
                            self.edit_mode = self
                                .pricing
                                .modes
                                .get(&self.edit_mode_name)
                                .cloned()
                                .unwrap_or_default();
                            self.persist_config();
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
                                self.pricing
                                    .modes
                                    .insert(name.clone(), self.edit_mode.clone());
                                self.edit_mode_name = name;
                                self.pricing.active_mode = self.edit_mode_name.clone();
                                self.new_mode_name.clear();
                                self.persist_config();
                            } else if self.pricing.modes.contains_key(&name) {
                                self.error = Some(format!("Pricing mode '{name}' already exists."));
                            }
                        }
                    });
                });
            if !open {
                self.price_editor_open = false;
            }
        }

        if self.binding_editor_open {
            let mut open = true;
            egui::Window::new("Binding Settings")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    let names: Vec<String> = self.pricing.binding_prices.keys().cloned().collect();
                    egui::ComboBox::from_label("Binding type")
                        .selected_text(&self.binding_edit_type)
                        .show_ui(ui, |ui| {
                            for name in &names {
                                if ui
                                    .selectable_label(self.binding_edit_type == *name, name)
                                    .clicked()
                                {
                                    self.binding_edit_type = name.clone();
                                    self.binding_edit_prices = self
                                        .pricing
                                        .binding_prices
                                        .get(name)
                                        .copied()
                                        .unwrap_or([0.0; 5]);
                                }
                            }
                        });
                    for (index, range) in [
                        "1-50 pages",
                        "51-100 pages",
                        "101-150 pages",
                        "151-200 pages",
                        "201-250 pages",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.add(
                            egui::Slider::new(&mut self.binding_edit_prices[index], 0.0..=10000.0)
                                .step_by(5.0)
                                .text(*range),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Save Binding").clicked() {
                            self.pricing
                                .binding_prices
                                .insert(self.binding_edit_type.clone(), self.binding_edit_prices);
                            self.binding_editor_open = false;
                            self.persist_config();
                        }
                        if ui.button("Close").clicked() {
                            self.binding_editor_open = false;
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.new_binding_type);
                        if ui.button("Add type").clicked() {
                            let name = self.new_binding_type.trim().to_string();
                            if !name.is_empty() && !self.pricing.binding_prices.contains_key(&name)
                            {
                                self.pricing.binding_prices.insert(name.clone(), [0.0; 5]);
                                self.binding_edit_type = name;
                                self.binding_edit_prices = [0.0; 5];
                                self.new_binding_type.clear();
                            } else if self.pricing.binding_prices.contains_key(&name) {
                                self.error = Some(format!("Binding type '{name}' already exists."));
                            }
                        }
                        if self.binding_edit_type != "None" && ui.button("Delete type").clicked() {
                            self.pricing.binding_prices.remove(&self.binding_edit_type);
                            if self.config.default_binding == self.binding_edit_type {
                                self.config.default_binding = "None".into();
                            }
                            if self.binding_type == self.binding_edit_type {
                                self.binding_type = "None".into();
                            }
                            self.binding_edit_type = "None".into();
                            self.binding_edit_prices = self
                                .pricing
                                .binding_prices
                                .get("None")
                                .copied()
                                .unwrap_or([0.0; 5]);
                        }
                    });
                });
            if !open {
                self.binding_editor_open = false;
            }
        }

        if self.bill_open {
            let mut open = true;
            egui::Window::new("Detailed Bill Breakdown")
                .open(&mut open)
                .resizable(true)
                .default_size([650.0, 500.0])
                .show(ctx, |ui| {
                    let color = self
                        .pages
                        .iter()
                        .filter(|p| p.is_color && !self.deleted.contains(&p.source_index))
                        .count();
                    let bw = self
                        .pages
                        .iter()
                        .filter(|p| !p.is_color && !self.deleted.contains(&p.source_index))
                        .count();
                    let color_indices = self.current_indices(true);
                    let bw_indices = self.current_indices(false);
                    let mode = self
                        .pricing
                        .modes
                        .get(&self.pricing.active_mode)
                        .cloned()
                        .unwrap_or_default();
                    let bw_first = bw.min(10);
                    let bw_after = bw.saturating_sub(10);
                    let binding = self.pricing.binding_cost(color + bw, &self.binding_type);
                    let binding_type = self.binding_type.as_str();
                    let total = self.pricing.calculate(color, bw, binding_type);
                    let file_name = self
                        .source_path
                        .as_deref()
                        .and_then(Path::file_name)
                        .and_then(|name| name.to_str())
                        .unwrap_or("—");
                    let palette = UiPalette::for_mode(self.config.dark_mode);
                    ui.horizontal(|ui| {
                        ui.strong("File Name:");
                        ui.label(file_name);
                    });
                    ui.horizontal(|ui| {
                        ui.strong("Paper Type:");
                        ui.label(&self.pricing.active_mode);
                    });
                    ui.add_space(8.0);
                    egui::Frame::group(ui.style())
                        .fill(palette.surface)
                        .show(ui, |ui| {
                            egui::Grid::new("bill-breakdown-table")
                                .num_columns(4)
                                .spacing([14.0, 7.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.strong("Item Description");
                                    ui.strong("Qty/Pages");
                                    ui.strong("Rate (₹)");
                                    ui.strong("Amount (₹)");
                                    ui.end_row();
                                    ui.separator();
                                    ui.separator();
                                    ui.separator();
                                    ui.separator();
                                    ui.end_row();

                                    ui.label("Color Pages");
                                    ui.label(color.to_string());
                                    ui.label(format!("₹{:.2}", mode.color_price));
                                    ui.label(format!("₹{:.2}", color as f64 * mode.color_price));
                                    ui.end_row();
                                    Self::bill_page_detail(ui, &color_indices);

                                    ui.label("B/W Pages (First 10)");
                                    ui.label(bw_first.to_string());
                                    ui.label(format!("₹{:.2}", mode.bw_price_first_10));
                                    ui.label(format!(
                                        "₹{:.2}",
                                        bw_first as f64 * mode.bw_price_first_10
                                    ));
                                    ui.end_row();
                                    Self::bill_page_detail(ui, &bw_indices[..bw_first]);

                                    ui.label("B/W Pages (After 10)");
                                    ui.label(bw_after.to_string());
                                    ui.label(format!("₹{:.2}", mode.bw_price_after_10));
                                    ui.label(format!(
                                        "₹{:.2}",
                                        bw_after as f64 * mode.bw_price_after_10
                                    ));
                                    ui.end_row();
                                    Self::bill_page_detail(ui, &bw_indices[bw_first..]);

                                    ui.label(format!("Binding ({binding_type})"));
                                    ui.label("—");
                                    ui.label("—");
                                    ui.label(format!("₹{binding:.2}"));
                                    ui.end_row();

                                    ui.separator();
                                    ui.separator();
                                    ui.separator();
                                    ui.separator();
                                    ui.end_row();
                                    ui.strong("TOTAL DUE:");
                                    ui.strong((color + bw).to_string());
                                    ui.label("");
                                    ui.colored_label(
                                        egui::Color32::from_rgb(31, 145, 78),
                                        egui::RichText::new(format!("₹{total:.2}")).strong(),
                                    );
                                    ui.end_row();
                                });
                        });
                });
            if !open {
                self.bill_open = false;
            }
        }

        self.show_settings(ctx);
        self.show_help(ctx);
        self.show_password_prompt(ctx);
        self.show_delete_confirmation(ctx);
        self.show_close_confirmation(ctx);
        self.show_exit_confirmation(ctx);
    }

    fn show_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        egui::Window::new("⚙  SETTINGS")
            .open(&mut open)
            .resizable(true)
            .default_size([850.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (SettingsTab::Print, "Print"),
                        (SettingsTab::Performance, "Performance"),
                        (SettingsTab::Defaults, "Defaults"),
                        (SettingsTab::Pricing, "Pricing"),
                    ] {
                        ui.selectable_value(&mut self.settings_tab, tab, label);
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("settings-tab-content")
                    .show(ui, |ui| match self.settings_tab {
                        SettingsTab::Print => {
                            ui.heading("Print Settings");
                            egui::ComboBox::from_label("Print Resolution (DPI)")
                                .selected_text(format!("{} DPI", self.config.print_dpi))
                                .show_ui(ui, |ui| {
                                    for dpi in [150_u32, 200, 300, 400, 600] {
                                        ui.selectable_value(
                                            &mut self.config.print_dpi,
                                            dpi,
                                            format!("{dpi}"),
                                        );
                                    }
                                });
                            ui.add(
                                egui::Slider::new(&mut self.config.cleanup_delay_seconds, 10..=300)
                                    .text("Temp file cleanup delay (seconds)"),
                            );
                            ui.checkbox(
                                &mut self.config.grayscale_bw,
                                "Force grayscale on B/W prints",
                            );
                            ui.checkbox(
                                &mut self.config.auto_save_settings,
                                "Remember last print settings",
                            );
                        }
                        SettingsTab::Performance => {
                            ui.heading("Performance Settings");
                            ui.label("Color Detection Quality:");
                            ui.horizontal(|ui| {
                                for (quality, label) in [
                                    (0.1, "Fast"),
                                    (0.3, "Normal"),
                                    (0.5, "High"),
                                    (1.0, "Maximum"),
                                ] {
                                    ui.radio_value(
                                        &mut self.config.detection_quality,
                                        quality,
                                        label,
                                    );
                                }
                            });
                            ui.label("Lower quality analyzes faster with less detail.");
                            ui.separator();
                            ui.label("Preview Rendering Quality:");
                            ui.horizontal(|ui| {
                                for (quality, label) in [
                                    (1.0, "Standard"),
                                    (1.5, "High"),
                                    (2.0, "Very High"),
                                    (3.0, "Maximum"),
                                ] {
                                    ui.radio_value(
                                        &mut self.config.preview_quality,
                                        quality,
                                        label,
                                    );
                                }
                            });
                            ui.label("Higher quality previews are sharper and use more memory.");
                        }
                        SettingsTab::Defaults => {
                            ui.heading("Default Print Settings");
                            egui::ComboBox::from_label("Paper Size")
                                .selected_text(&self.config.default_paper)
                                .show_ui(ui, |ui| {
                                    for paper in paper_size_names() {
                                        ui.selectable_value(
                                            &mut self.config.default_paper,
                                            (*paper).into(),
                                            *paper,
                                        );
                                    }
                                });
                            ui.horizontal(|ui| {
                                ui.label("Orientation:");
                                for value in ["Portrait", "Landscape", "Auto"] {
                                    ui.radio_value(
                                        &mut self.config.default_orientation,
                                        value.into(),
                                        value,
                                    );
                                }
                            });
                            egui::ComboBox::from_label("Default Scale Mode")
                                .selected_text(&self.config.default_scale)
                                .show_ui(ui, |ui| {
                                    for value in [
                                        "Fit to Page",
                                        "Actual Size (100%)",
                                        "Shrink to Fit",
                                        "Fill Page (Crop)",
                                        "Custom %...",
                                    ] {
                                        ui.selectable_value(
                                            &mut self.config.default_scale,
                                            value.into(),
                                            value,
                                        );
                                    }
                                });
                            egui::ComboBox::from_label("Default Binding")
                                .selected_text(&self.config.default_binding)
                                .show_ui(ui, |ui| {
                                    for name in self.pricing.binding_prices.keys() {
                                        ui.selectable_value(
                                            &mut self.config.default_binding,
                                            name.clone(),
                                            name,
                                        );
                                    }
                                });
                            egui::ComboBox::from_label("Default Thumbnail Zoom")
                                .selected_text(&self.config.zoom_level)
                                .show_ui(ui, |ui| {
                                    for value in ["XS", "S", "M", "L", "XL"] {
                                        ui.selectable_value(
                                            &mut self.config.zoom_level,
                                            value.into(),
                                            value,
                                        );
                                    }
                                });
                            egui::ComboBox::from_label("Default Page View")
                                .selected_text(&self.config.view_mode)
                                .show_ui(ui, |ui| {
                                    for value in ["Grid", "List"] {
                                        ui.selectable_value(
                                            &mut self.config.view_mode,
                                            value.into(),
                                            value,
                                        );
                                    }
                                });
                        }
                        SettingsTab::Pricing => {
                            ui.heading("Pricing");
                            egui::ComboBox::from_label("Active Pricing Mode")
                                .selected_text(&self.pricing.active_mode)
                                .show_ui(ui, |ui| {
                                    for name in self.pricing.modes.keys() {
                                        ui.selectable_value(
                                            &mut self.pricing.active_mode,
                                            name.clone(),
                                            name,
                                        );
                                    }
                                });
                            if let Some(mode) =
                                self.pricing.modes.get_mut(&self.pricing.active_mode)
                            {
                                ui.add(
                                    egui::DragValue::new(&mut mode.color_price)
                                        .prefix("Color page ₹")
                                        .speed(0.5),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut mode.bw_price_first_10)
                                        .prefix("B/W first 10 pages ₹")
                                        .speed(0.5),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut mode.bw_price_after_10)
                                        .prefix("B/W after 10 pages ₹")
                                        .speed(0.5),
                                );
                            }
                            ui.horizontal(|ui| {
                                if ui.button("⚙ Edit Binding Prices").clicked() {
                                    self.open_binding_editor();
                                }
                                if ui.button("Manage Price Modes").clicked() {
                                    self.open_price_editor();
                                }
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Reset to Defaults").clicked() {
                        let defaults = AppConfig::default();
                        self.config = defaults.clone();
                        self.detection = defaults.detection;
                        self.pricing = defaults.pricing;
                        self.binding_type = defaults.default_binding;
                        self.zoom_level = defaults.zoom_level;
                        self.view_mode = defaults.view_mode;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Save Settings")
                                        .color(egui::Color32::WHITE),
                                )
                                .fill(egui::Color32::from_rgb(204, 0, 0)),
                            )
                            .clicked()
                        {
                            let detection_changed = self
                                .settings_snapshot
                                .as_ref()
                                .map(|snapshot| {
                                    snapshot.detection != self.detection
                                        || snapshot.config.detection_quality
                                            != self.config.detection_quality
                                })
                                .unwrap_or(self.config.detection != self.detection);
                            self.config.detection = self.detection;
                            self.config.pricing = self.pricing.clone();
                            self.binding_type = self.config.default_binding.clone();
                            self.zoom_level = self.config.zoom_level.clone();
                            self.view_mode = self.config.view_mode.clone();
                            self.persist_config();
                            if detection_changed {
                                self.reanalyze();
                            }
                            self.settings_snapshot = None;
                            self.settings_open = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.cancel_settings();
                        }
                    });
                });
            });
        if !open {
            self.cancel_settings();
        }
    }

    fn show_help(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Shortcuts & Help").open(&mut open).resizable(false)
            .show(ctx, |ui| {
                ui.heading("Keyboard shortcuts");
                for (shortcut, action) in [
                    ("Ctrl+O", "Open a PDF"),
                    ("Ctrl+S", "Save Color pages"),
                    ("Ctrl+Shift+S", "Save B/W pages"),
                    ("Ctrl+P", "Print"),
                    ("Ctrl+Z", "Undo the last page operation"),
                    ("Ctrl+R", "Rotate selected pages clockwise"),
                    ("Ctrl+W", "Close the current document"),
                    ("A", "Select all pages"),
                    ("M", "Move selected pages to the other panel"),
                    ("Delete", "Mark selected pages for deletion"),
                    ("Space", "Preview the selected page"),
                    ("Escape", "Clear selection"),
                    ("F1", "Show this help"),
                ] {
                    ui.horizontal(|ui| {
                        ui.monospace(shortcut);
                        ui.label(action);
                    });
                }
                ui.separator();
                ui.label("Select pages with Ctrl-click or Shift-click. Drag a page into the opposite panel to reclassify it.");
                if ui.button("Close").clicked() {
                    self.help_open = false;
                }
            });
        if !open {
            self.help_open = false;
        }
    }

    fn show_close_confirmation(&mut self, ctx: &egui::Context) {
        let Some(index) = self.close_confirmation else {
            return;
        };
        let title = self
            .tabs
            .get(index)
            .and_then(|tab| tab.source_path.as_ref())
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("New Tab")
            .to_string();
        let mut decision = None;
        egui::Window::new("Close document tab")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Close '{title}'? In-memory page changes will be lost."
                ));
                ui.horizontal(|ui| {
                    if ui.button("Close tab").clicked() {
                        decision = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        decision = Some(false);
                    }
                });
            });
        if let Some(close) = decision {
            self.close_confirmation = None;
            if close {
                self.remove_tab(index);
            }
        }
    }

    fn show_delete_confirmation(&mut self, ctx: &egui::Context) {
        if !self.delete_confirmation_open {
            return;
        }

        let count = self.selected.len();
        let mut decision = None;
        egui::Window::new("Delete selected pages")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Mark {count} page(s) for deletion? They will be removed when you save."
                ));
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        decision = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        decision = Some(false);
                    }
                });
            });
        if let Some(confirmed) = decision {
            if confirmed {
                self.confirm_delete_selected();
            } else {
                self.delete_confirmation_open = false;
            }
        }
    }

    fn show_password_prompt(&mut self, ctx: &egui::Context) {
        let Some((tab_id, path)) = self.password_prompt.clone() else {
            return;
        };
        let mut decision = None;
        egui::Window::new("PDF password")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Enter the password for {}:", path.display()));
                ui.add(egui::TextEdit::singleline(&mut self.password_input).password(true));
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() {
                        decision = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        decision = Some(false);
                    }
                });
            });
        if let Some(submit) = decision {
            self.password_prompt = None;
            if submit {
                self.start_analysis(path, Some(self.password_input.clone()), tab_id);
            } else if tab_id == self.active_tab_id() {
                self.status = "Password entry cancelled.".into();
            }
            self.password_input.clear();
        }
    }

    fn show_exit_confirmation(&mut self, ctx: &egui::Context) {
        if !self.exit_confirmation_open {
            return;
        }
        egui::Window::new("Exit PDF Color Splitter")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Close the application and all open PDF tabs?");
                ui.horizontal(|ui| {
                    if ui.button("Exit").clicked() {
                        self.exit_confirmation_open = false;
                        self.allow_exit_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button("Cancel").clicked() {
                        self.exit_confirmation_open = false;
                    }
                });
            });
    }

    fn push_undo(&mut self) {
        let states = self
            .pages
            .iter()
            .map(|page| PageState {
                source_index: page.source_index,
                is_color: page.is_color,
                manually_classified: page.manually_classified,
                rotation_degrees: page.rotation_degrees,
            })
            .collect();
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
                if let Some(state) = snapshot
                    .states
                    .iter()
                    .find(|s| s.source_index == page.source_index)
                {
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
        self.selected = self
            .pages
            .iter()
            .filter(|page| !self.deleted.contains(&page.source_index))
            .map(|page| page.source_index)
            .collect();
    }

    fn select_range(&mut self, color: bool) {
        let panel = usize::from(!color);
        let parsed = parse_ranges(&self.range_input[panel], self.pages.len());
        let panel_indices: HashSet<usize> = self
            .pages
            .iter()
            .filter(|page| page.is_color == color)
            .map(|page| page.source_index)
            .collect();
        self.selected.retain(|index| !panel_indices.contains(index));
        self.selected.extend(parsed.into_iter().filter(|index| {
            !self.deleted.contains(index)
                && self
                    .pages
                    .iter()
                    .any(|page| page.source_index == *index && page.is_color == color)
        }));
        self.status = format!(
            "{} page(s) selected in {}: {}",
            self.selected
                .iter()
                .filter(|index| panel_indices.contains(index))
                .count(),
            if color { "Color" } else { "B/W" },
            ranges_str(self.selected.iter().copied())
        );
        self.range_input[panel].clear();
    }

    fn jump_to_page(&mut self) {
        let Ok(page_number) = self.jump_input.trim().parse::<usize>() else {
            self.status = "Enter a valid page number.".into();
            return;
        };
        if !(1..=self.pages.len()).contains(&page_number) {
            self.status = format!("Page number must be between 1 and {}.", self.pages.len());
            return;
        }
        let index = page_number - 1;
        if self.deleted.contains(&index) {
            self.status = format!("Page {page_number} is marked for deletion.");
            return;
        }
        self.selected.clear();
        self.selected.insert(index);
        if let Some(page) = self.pages.iter().find(|page| page.source_index == index) {
            self.last_selected[usize::from(!page.is_color)] = Some(index);
        }
        self.jump_target = Some(index);
        self.status = format!("Selected page {page_number}.");
    }

    fn move_all_to(&mut self, color: bool) {
        if self
            .pages
            .iter()
            .all(|page| self.deleted.contains(&page.source_index) || page.is_color == color)
        {
            self.status = format!(
                "All pages are already in the {} panel.",
                if color { "Color" } else { "B/W" }
            );
            return;
        }
        self.push_undo();
        for page in &mut self.pages {
            if !self.deleted.contains(&page.source_index) {
                page.is_color = color;
                page.manually_classified = true;
            }
        }
        self.status = format!(
            "Moved all pages to the {} panel.",
            if color { "Color" } else { "B/W" }
        );
    }

    fn sort_pages(&mut self) {
        self.pages.sort_by_key(|page| page.source_index);
        self.status = "Pages sorted by original page number.".into();
    }

    fn delete_selected(&mut self) {
        if self.selected.is_empty() {
            self.status = "Select pages to delete first.".into();
            return;
        }
        self.delete_confirmation_open = true;
    }

    fn confirm_delete_selected(&mut self) {
        self.push_undo();
        let count = self.selected.len();
        self.deleted.extend(self.selected.drain());
        self.status = format!("{count} page(s) marked for deletion. Save to apply.");
        self.delete_confirmation_open = false;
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
        self.pages
            .iter()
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
        self.status = format!(
            "{changed} page(s) moved to {}.",
            if color { "Color" } else { "B/W" }
        );
        self.selected.clear();
    }

    fn current_indices(&self, color: bool) -> Vec<usize> {
        self.pages
            .iter()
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
        if let Some(folder) = rfd::FileDialog::new()
            .set_directory(source.parent().unwrap_or_else(|| Path::new(".")))
            .pick_folder()
        {
            let color_path = folder.join(format!("{}_color.pdf", file_stem(&source)));
            let bw_path = folder.join(format!("{}_bw.pdf", file_stem(&source)));
            let color = self.current_indices(true);
            let bw = self.current_indices(false);
            let color_rotations = self.selected_rotations(&color);
            let bw_rotations = self.selected_rotations(&bw);
            let mut messages = Vec::new();

            if !color.is_empty() {
                match pdf::export_pages(
                    &source,
                    &color,
                    &color_rotations,
                    &color_path,
                    self.pdf_password.as_deref(),
                ) {
                    Ok(()) => messages.push(format!("Color: {}", color_path.display())),
                    Err(err) => messages.push(format!("Color export failed: {err:#}")),
                }
            } else {
                messages.push("No Color pages to save".into());
            }

            if !bw.is_empty() {
                match pdf::export_pages(
                    &source,
                    &bw,
                    &bw_rotations,
                    &bw_path,
                    self.pdf_password.as_deref(),
                ) {
                    Ok(()) => messages.push(format!("B/W: {}", bw_path.display())),
                    Err(err) => messages.push(format!("B/W export failed: {err:#}")),
                }
            } else {
                messages.push("No B/W pages to save".into());
            }
            self.status = messages.join(" | ");
        }
    }

    fn merge_document(&mut self) {
        let Some(source) = self.source_path.clone() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        let indices: Vec<usize> = self
            .pages
            .iter()
            .filter(|page| !self.deleted.contains(&page.source_index))
            .map(|page| page.source_index)
            .collect();
        if indices.is_empty() {
            self.status = "There are no pages to merge.".into();
            return;
        }
        let rotations = self.selected_rotations(&indices);
        let default_name = format!("{}_merged.pdf", file_stem(&source));
        if let Some(output) = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_file_name(&default_name)
            .save_file()
        {
            self.export_to(&source, &indices, &rotations, &output);
        }
    }

    fn open_pages_in_default_viewer(&mut self, color: Option<bool>) {
        if color.is_none() {
            self.open_both_categories_in_default_viewer();
            return;
        }
        let Some(source) = self.source_path.clone() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        let is_color = color.unwrap_or(false);
        let (output, count) = match self.prepare_viewer_pdf(&source, is_color) {
            Ok(result) => result,
            Err(message) => {
                self.error = Some(message);
                self.status = "Could not prepare PDF for viewer.".into();
                return;
            }
        };
        match launch_default_pdf_viewer(&output) {
            Ok(()) => self.status = format!("Opened {count} page(s) in the default PDF viewer."),
            Err(message) => {
                self.error = Some(message);
                self.status = "Could not open exported PDF.".into();
            }
        }
    }

    fn open_both_categories_in_default_viewer(&mut self) {
        let Some(source) = self.source_path.clone() else {
            self.status = "Open a PDF first.".into();
            return;
        };
        let color_pdf = self.prepare_viewer_pdf(&source, true);
        let bw_pdf = self.prepare_viewer_pdf(&source, false);
        let ((color_path, color_count), (bw_path, bw_count)) = match (color_pdf, bw_pdf) {
            (Ok(color), Ok(bw)) => (color, bw),
            (Err(message), _) | (_, Err(message)) => {
                self.error = Some(message);
                self.status = "Could not prepare both PDFs for viewing.".into();
                return;
            }
        };

        let color_result = launch_default_pdf_viewer(&color_path);
        let bw_result = launch_default_pdf_viewer(&bw_path);
        match (color_result, bw_result) {
            (Ok(()), Ok(())) => {
                self.status = format!(
                    "Opened Color ({color_count} pages) and B/W ({bw_count} pages) PDFs separately."
                );
            }
            (Err(color_error), Ok(())) => {
                self.error = Some(format!("Color PDF: {color_error}"));
                self.status = "Opened B/W PDF; Color PDF could not be opened.".into();
            }
            (Ok(()), Err(bw_error)) => {
                self.error = Some(format!("B/W PDF: {bw_error}"));
                self.status = "Opened Color PDF; B/W PDF could not be opened.".into();
            }
            (Err(color_error), Err(bw_error)) => {
                self.error = Some(format!("Color PDF: {color_error}; B/W PDF: {bw_error}"));
                self.status = "Could not open either exported PDF.".into();
            }
        }
    }

    fn prepare_viewer_pdf(&self, source: &Path, color: bool) -> Result<(PathBuf, usize), String> {
        let indices = self.current_indices(color);
        if indices.is_empty() {
            return Err(format!(
                "No {} pages are available.",
                if color { "Color" } else { "B/W" }
            ));
        }
        let rotations = self.selected_rotations(&indices);
        let label = if color { "color" } else { "bw" };
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let output =
            std::env::temp_dir().join(format!("{}_{label}_{stamp}.pdf", file_stem(source)));
        pdf::export_pages(
            source,
            &indices,
            &rotations,
            &output,
            self.pdf_password.as_deref(),
        )
        .map_err(|err| {
            format!(
                "Could not prepare the {} PDF: {err:#}",
                label.to_uppercase()
            )
        })?;
        Ok((output, indices.len()))
    }

    fn export_to(
        &mut self,
        source: &Path,
        indices: &[usize],
        rotations: &HashMap<usize, i32>,
        output: &Path,
    ) {
        match pdf::export_pages(
            source,
            indices,
            rotations,
            output,
            self.pdf_password.as_deref(),
        ) {
            Ok(()) => {
                self.status = format!("Saved {} page(s): {}", indices.len(), output.display())
            }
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

    fn update_panel_selection(
        selected: &mut HashSet<usize>,
        last_selected: &mut Option<usize>,
        visible: &[&PageInfo],
        page_index: usize,
        ctrl: bool,
        shift: bool,
    ) {
        let panel_indices: HashSet<usize> = visible.iter().map(|page| page.source_index).collect();
        if shift {
            let anchor = (*last_selected).unwrap_or(page_index);
            let start = anchor.min(page_index);
            let end = anchor.max(page_index);
            if !ctrl {
                selected.retain(|index| !panel_indices.contains(index));
            }
            selected.extend(
                visible
                    .iter()
                    .filter(|page| (start..=end).contains(&page.source_index))
                    .map(|page| page.source_index),
            );
        } else if ctrl {
            if !selected.insert(page_index) {
                selected.remove(&page_index);
            }
        } else {
            selected.retain(|index| !panel_indices.contains(index));
            selected.insert(page_index);
        }
        *last_selected = Some(page_index);
    }

    fn show_page_context_menu(
        response: egui::Response,
        source_index: usize,
        color: bool,
        page_action: &mut Option<PageContextAction>,
    ) {
        response.context_menu(|ui| {
            if ui.button("👁  Preview").clicked() {
                *page_action = Some(PageContextAction::Preview(source_index));
                ui.close_menu();
            }
            ui.separator();
            if ui
                .button(if color {
                    "→  Move to B/W"
                } else {
                    "←  Move to Color"
                })
                .clicked()
            {
                *page_action = Some(PageContextAction::Move(source_index, !color));
                ui.close_menu();
            }
            ui.separator();
            for (label, degrees) in [
                ("↻  Rotate +90° CW", 90),
                ("↺  Rotate -90° CCW", -90),
                ("↕  Rotate 180°", 180),
            ] {
                if ui.button(label).clicked() {
                    *page_action = Some(PageContextAction::Rotate(source_index, degrees));
                    ui.close_menu();
                }
            }
            if ui.button("⟲  Reset Rotation").clicked() {
                *page_action = Some(PageContextAction::ResetRotation(source_index));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("🗑  Delete Selected").clicked() {
                *page_action = Some(PageContextAction::Delete(source_index));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("✓  Select All in Panel").clicked() {
                *page_action = Some(PageContextAction::SelectAll(color));
                ui.close_menu();
            }
            if ui.button("✕  Deselect Panel").clicked() {
                *page_action = Some(PageContextAction::DeselectAll(color));
                ui.close_menu();
            }
        });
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
        dragging_page: &mut Option<(usize, bool)>,
        drop_target: &mut Option<bool>,
        page_action: &mut Option<PageContextAction>,
        range_input: &mut String,
        range_action: &mut Option<bool>,
        panel_price: f64,
        scroll_target: Option<usize>,
        palette: UiPalette,
    ) {
        let title = if color {
            "Color pages"
        } else {
            "Black & white pages"
        };
        let visible: Vec<&PageInfo> = pages
            .iter()
            .filter(|page| page.is_color == color && !deleted.contains(&page.source_index))
            .collect();
        let count = visible.len();
        let (requested_thumb_width, requested_thumb_height, grid_columns) = match zoom_level {
            "XS" => (90.0, 120.0, 4),
            "S" => (120.0, 160.0, 3),
            "L" => (200.0, 265.0, 2),
            "XL" => (260.0, 345.0, 2),
            _ => (150.0, 200.0, 3),
        };
        let panel_width = ui.available_width();
        let panel_content_width = (panel_width - 30.0).max(64.0);
        let columns = if view_mode == "List" {
            1
        } else {
            responsive_grid_columns(panel_width, requested_thumb_width + 12.0, grid_columns)
        };
        let cell_width =
            (panel_content_width - 8.0 * (columns.saturating_sub(1) as f32)) / columns as f32;
        let thumb_width = if view_mode == "List" {
            (cell_width - 12.0).max(48.0)
        } else {
            (cell_width - 12.0).min(requested_thumb_width).max(48.0)
        };
        let thumb_height = requested_thumb_height * (thumb_width / requested_thumb_width);
        let list_metric_width = (panel_content_width - 74.0).clamp(24.0, 90.0);
        let cell_height = if view_mode == "List" {
            88.0
        } else {
            thumb_height + 24.0
        };

        let accent = if color {
            egui::Color32::from_rgb(204, 0, 0)
        } else {
            egui::Color32::from_rgb(20, 115, 230)
        };
        let panel = egui::Frame::new()
            .fill(palette.surface)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                let (accent_bar, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 3.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(accent_bar, 0.0, accent);
                egui::Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(accent, "●");
                            ui.heading(title);
                            ui.label(format!("{count} pages"));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.colored_label(accent, format!("₹{panel_price:.2}"));
                                },
                            );
                        });
                    });
                ui.separator();
                egui::Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let page_list =
                                ranges_str(visible.iter().map(|page| page.source_index));
                            ui.label(
                                egui::RichText::new(format!("Pages: {page_list}"))
                                    .color(palette.muted),
                            );
                            if ui
                                .small_button("⎘")
                                .on_hover_text("Copy page ranges")
                                .clicked()
                            {
                                ctx.copy_text(page_list);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Range:");
                            let response = ui.add(
                                egui::TextEdit::singleline(range_input)
                                    .desired_width(140.0)
                                    .hint_text("1-5, 10, 20-25"),
                            );
                            let enter_pressed = response.lost_focus()
                                && ctx.input(|input| input.key_pressed(egui::Key::Enter));
                            if ui.button("Go").clicked() || enter_pressed {
                                *range_action = Some(color);
                            }
                        });
                    });
                egui::Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(egui::Margin::symmetric(6, 5))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("page-panel-scroll", color))
                            .max_height(ui.available_height())
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Grid::new(("page-grid", color))
                                    .num_columns(columns)
                                    .spacing([8.0, 8.0])
                                    .show(ui, |ui| {
                                        for (position, page) in visible.iter().enumerate() {
                                            let texture = textures
                                                .entry(page.source_index)
                                                .or_insert_with(|| {
                                                    let image =
                                                        egui::ColorImage::from_rgba_unmultiplied(
                                                            [
                                                                page.thumbnail_width,
                                                                page.thumbnail_height,
                                                            ],
                                                            &page.thumbnail_rgba,
                                                        );
                                                    ctx.load_texture(
                                                        format!("page-{}", page.source_index),
                                                        image,
                                                        egui::TextureOptions::LINEAR,
                                                    )
                                                });
                                            let is_selected =
                                                selected.contains(&page.source_index);
                                            let card_fill = if is_selected {
                                                palette.selection
                                            } else {
                                                palette.surface
                                            };
                                            let card_stroke = if is_selected {
                                                egui::Color32::from_rgb(20, 115, 230)
                                            } else {
                                                palette.border
                                            };
                                            let (image_response, text_response) = ui
                                                .allocate_ui_with_layout(
                                                    egui::vec2(cell_width, cell_height),
                                                    egui::Layout::top_down(egui::Align::Center),
                                                    |ui| {
                                                        egui::Frame::new()
                                                            .fill(card_fill)
                                                            .stroke(egui::Stroke::new(
                                                                1.0_f32,
                                                                card_stroke,
                                                            ))
                                                            .inner_margin(
                                                                egui::Margin::symmetric(5, 5),
                                                            )
                                                            .show(ui, |ui| {
                                                        if view_mode == "List" {
                                                            ui.horizontal(|ui| {
                                                                let image_response = ui.add(
                                                                    egui::Image::new((
                                                                        texture.id(),
                                                                        egui::vec2(48.0, 64.0),
                                                                    ))
                                                                    .sense(
                                                                        egui::Sense::click_and_drag(),
                                                                    ),
                                                                );
                                                                let text_response = ui
                                                                    .vertical(|ui| {
                                                                        let title_response =
                                                                            ui.selectable_label(
                                                                                is_selected,
                                                                                format!(
                                                                                    "{}  Page {}{}",
                                                                                    if color {
                                                                                        "●"
                                                                                    } else {
                                                                                        "○"
                                                                                    },
                                                                                    page.source_index
                                                                                        + 1,
                                                                                    if page.rotation_degrees
                                                                                        != 0
                                                                                    {
                                                                                        format!(
                                                                                            "  ↻{}°",
                                                                                            page.rotation_degrees
                                                                                        )
                                                                                    } else {
                                                                                        String::new()
                                                                                    },
                                                                                ),
                                                                            );
                                                                        ui.label(format!(
                                                                            "C:{:.1}%  I:{:.1}%{}",
                                                                            page.color_percent,
                                                                            page.ink_percent,
                                                                            if page.manually_classified {
                                                                                "  Manual"
                                                                            } else {
                                                                                ""
                                                                            },
                                                                        ));
                                                                        Self::metric_bar(
                                                                            ui,
                                                                            page.color_percent,
                                                                            list_metric_width,
                                                                            accent,
                                                                            palette.metric_background,
                                                                        );
                                                                        title_response
                                                                    })
                                                                    .inner;
                                                                (image_response, text_response)
                                                            })
                                                            .inner
                                                        } else {
                                                            ui.vertical_centered(|ui| {
                                                                let image_response = ui.add(
                                                                    egui::Image::new((
                                                                        texture.id(),
                                                                        egui::vec2(
                                                                            thumb_width,
                                                                            thumb_height - 28.0,
                                                                        ),
                                                                    ))
                                                                    .sense(
                                                                        egui::Sense::click_and_drag(),
                                                                    ),
                                                                );
                                                                let text_response =
                                                                    ui.selectable_label(
                                                                        is_selected,
                                                                        format!(
                                                                            "{} Pg {}  C:{:.0}% I:{:.0}%{}{}",
                                                                            if color { "●" } else { "○" },
                                                                            page.source_index + 1,
                                                                            page.color_percent,
                                                                            page.ink_percent,
                                                                            if page.manually_classified {
                                                                                " Manual"
                                                                            } else {
                                                                                ""
                                                                            },
                                                                            if page.rotation_degrees != 0 {
                                                                                format!(" ↻{}°", page.rotation_degrees)
                                                                            } else {
                                                                                String::new()
                                                                            },
                                                                        ),
                                                                    );
                                                                Self::metric_bar(
                                                                    ui,
                                                                    page.color_percent,
                                                                    thumb_width - 8.0,
                                                                    accent,
                                                                    palette.metric_background,
                                                                );
                                                                Self::metric_bar(
                                                                    ui,
                                                                    page.ink_percent,
                                                                    thumb_width - 8.0,
                                                                    egui::Color32::from_rgb(
                                                                        110, 110, 110,
                                                                    ),
                                                                    palette.metric_background,
                                                                );
                                                                (image_response, text_response)
                                                            })
                                                            .inner
                                                        }
                                                            })
                                                            .inner
                                                    },
                                                )
                                                .inner;

                                            if scroll_target == Some(page.source_index) {
                                                ui.scroll_to_rect(image_response.rect, None);
                                            }
                                            if image_response.drag_started() {
                                                *dragging_page = Some((page.source_index, color));
                                            }
                                            if image_response.dragged() {
                                                ui.ctx().set_cursor_icon(
                                                    egui::CursorIcon::Grabbing,
                                                );
                                            }
                                            if image_response.double_clicked()
                                                || text_response.double_clicked()
                                            {
                                                *preview_page = Some(page.source_index);
                                            } else if image_response.clicked()
                                                || text_response.clicked()
                                            {
                                                let (ctrl, shift) = ctx.input(|input| {
                                                    (input.modifiers.ctrl, input.modifiers.shift)
                                                });
                                                Self::update_panel_selection(
                                                    selected,
                                                    last_selected,
                                                    &visible,
                                                    page.source_index,
                                                    ctrl,
                                                    shift,
                                                );
                                            }
                                            Self::show_page_context_menu(
                                                image_response,
                                                page.source_index,
                                                color,
                                                page_action,
                                            );
                                            Self::show_page_context_menu(
                                                text_response,
                                                page.source_index,
                                                color,
                                                page_action,
                                            );
                                            if (position + 1) % columns == 0 {
                                                ui.end_row();
                                            }
                                        }
                                        if count == 0 {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "No {title}.\n\nOpen a PDF to get started."
                                                ))
                                                .color(palette.muted),
                                            );
                                        }
                                    });
                            });
                    });
            });
        if let Some((dragged_page, from_color)) = *dragging_page {
            if panel.response.hovered() && color != from_color {
                *drop_target = Some(color);
                let rect = panel.response.rect.shrink(2.0);
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    2.0,
                    egui::Color32::from_rgba_unmultiplied(20, 115, 230, 28),
                );
                let stroke = egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(20, 115, 230));
                let corners = [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ];
                for edge in corners.windows(2) {
                    painter.line_segment([edge[0], edge[1]], stroke);
                }
            }
            if color == from_color {
                let selected_count = visible
                    .iter()
                    .filter(|page| selected.contains(&page.source_index))
                    .count();
                let drag_count = if selected.contains(&dragged_page) {
                    selected_count
                } else {
                    1
                };
                if let Some(pointer) = ctx.input(|input| input.pointer.interact_pos()) {
                    egui::Area::new(egui::Id::new("page-drag-ghost"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pointer + egui::vec2(16.0, 12.0))
                        .show(ctx, |ui| {
                            egui::Frame::new()
                                .fill(palette.selection)
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    egui::Color32::from_rgb(20, 115, 230),
                                ))
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.label(format!(
                                        "{}  {drag_count} page{}",
                                        if from_color { "🎨" } else { "◑" },
                                        if drag_count == 1 { "" } else { "s" }
                                    ));
                                });
                        });
                }
            }
        }
    }

    fn metric_bar(
        ui: &mut egui::Ui,
        percent: f32,
        width: f32,
        fill: egui::Color32,
        background: egui::Color32,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width.max(0.0), 5.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, background);
        let fill_rect = egui::Rect::from_min_size(
            rect.min,
            egui::vec2(
                rect.width() * (percent / 100.0).clamp(0.0, 1.0),
                rect.height(),
            ),
        );
        ui.painter().rect_filled(fill_rect, 2.0, fill);
    }

    fn show_preview(&mut self, ctx: &egui::Context) {
        let Some(index) = self.preview_page else {
            return;
        };
        let needs_render = self.preview_texture.as_ref().map(|(page, _)| *page) != Some(index);
        if needs_render {
            if let Some(path) = self.source_path.clone() {
                match pdf::render_page_preview(
                    &path,
                    index,
                    (1000.0 * self.config.preview_quality).round() as i32,
                    self.pdf_password.as_deref(),
                ) {
                    Ok(rgb) => {
                        let rgba = image::DynamicImage::ImageRgb8(rgb).to_rgba8();
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        );
                        self.preview_texture = Some((
                            index,
                            ctx.load_texture(
                                format!("full-page-{index}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            ),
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

fn launch_default_pdf_viewer(output: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let operation: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let file: Vec<u16> = output
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if result as isize <= 32 {
            Err(format!(
                "Windows could not open the exported PDF (ShellExecute code {}).",
                result as isize
            ))
        } else {
            Ok(())
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(output)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Could not launch the default PDF viewer: {err}"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(output)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Could not launch the default PDF viewer: {err}"))
    }
}

fn responsive_grid_columns(panel_width: f32, tile_width: f32, max_columns: usize) -> usize {
    let usable_width = (panel_width - 30.0).max(64.0);
    (((usable_width + 8.0) / (tile_width + 8.0)).floor() as usize).clamp(1, max_columns.max(1))
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("document")
        .to_string()
}

fn paper_size_names() -> &'static [&'static str] {
    &[
        "Letter (8.5×11\")",
        "Legal (8.5×14\")",
        "Tabloid (11×17\")",
        "A3 (297×420mm)",
        "A4 (210×297mm)",
        "A5 (148×210mm)",
        "A6 (105×148mm)",
        "B4 (257×364mm)",
        "B5 (176×250mm)",
        "Executive (7.25×10.5\")",
        "Statement (5.5×8.5\")",
        "Custom...",
    ]
}

impl eframe::App for PdfSplitterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dark_mode = self.config.dark_mode;
        let palette = UiPalette::for_mode(dark_mode);
        let mut visuals = if dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = palette.panel;
        visuals.window_fill = palette.surface;
        visuals.extreme_bg_color = palette.canvas;
        visuals.faint_bg_color = palette.panel;
        visuals.selection.bg_fill = palette.selection;
        visuals.override_text_color = Some(palette.text);
        visuals.weak_text_color = palette.muted;
        visuals.window_stroke = egui::Stroke::new(1.0, palette.border);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, palette.text);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, palette.text);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, palette.text);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, palette.text);
        visuals.widgets.inactive.bg_fill = palette.control;
        visuals.widgets.hovered.bg_fill = palette.control_hover;
        visuals.widgets.active.bg_fill = palette.control_active;
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
        ctx.set_visuals(visuals);
        ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 8.0);
            style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
            style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
            style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        });

        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if close_requested && !self.allow_exit_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.exit_confirmation_open = true;
        }
        let (
            ctrl_o,
            ctrl_s,
            ctrl_shift_s,
            ctrl_z,
            ctrl_r,
            ctrl_p,
            ctrl_w,
            delete,
            select_all,
            move_selected,
            escape,
            space,
            help,
        ) = ctx.input(|input| {
            (
                input.modifiers.ctrl && input.key_pressed(egui::Key::O),
                input.modifiers.ctrl && input.key_pressed(egui::Key::S) && !input.modifiers.shift,
                input.modifiers.ctrl && input.modifiers.shift && input.key_pressed(egui::Key::S),
                input.modifiers.ctrl && input.key_pressed(egui::Key::Z),
                input.modifiers.ctrl && input.key_pressed(egui::Key::R),
                input.modifiers.ctrl && input.key_pressed(egui::Key::P),
                input.modifiers.ctrl && input.key_pressed(egui::Key::W),
                input.key_pressed(egui::Key::Delete),
                input.key_pressed(egui::Key::A) && !input.modifiers.ctrl,
                input.key_pressed(egui::Key::M),
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::Space),
                input.key_pressed(egui::Key::F1),
            )
        });
        if ctrl_o {
            self.open_dialog();
        }
        if ctrl_s {
            self.save_category(true);
        }
        if ctrl_shift_s {
            self.save_category(false);
        }
        if ctrl_z {
            self.undo();
        }
        if ctrl_r {
            self.rotate_selected(90);
        }
        if ctrl_p {
            self.open_print_dialog();
        }
        if ctrl_w {
            self.request_close_tab(self.active_tab);
        }
        if help {
            self.help_open = true;
        }
        if delete {
            self.delete_selected();
        }
        if select_all {
            self.select_all();
        }
        if escape {
            self.selected.clear();
        }
        if move_selected && !self.selected.is_empty() {
            let selected_color = self
                .pages
                .iter()
                .filter(|page| self.selected.contains(&page.source_index))
                .all(|page| page.is_color);
            let selected_bw = self
                .pages
                .iter()
                .filter(|page| self.selected.contains(&page.source_index))
                .all(|page| !page.is_color);
            if selected_color {
                self.reclassify_selected(false);
            } else if selected_bw {
                self.reclassify_selected(true);
            }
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
                if path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
                {
                    self.open_path(path);
                }
            }
        }

        let tab_labels: Vec<(usize, String)> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let label = tab
                    .source_path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or("New Tab")
                    .to_string();
                (index, label)
            })
            .collect();
        let mut switch_to = None;
        let mut close_tab = None;
        let mut add_tab = false;
        egui::TopBottomPanel::top("document-tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (index, label) in &tab_labels {
                    if ui
                        .selectable_label(*index == self.active_tab, label)
                        .clicked()
                    {
                        switch_to = Some(*index);
                    }
                    if ui.small_button("×").on_hover_text("Close tab").clicked() {
                        close_tab = Some(*index);
                    }
                }
                if ui.button("+").on_hover_text("New tab").clicked() {
                    add_tab = true;
                }
            });
        });
        if let Some(index) = switch_to {
            self.switch_tab(index);
        }
        if let Some(index) = close_tab {
            self.request_close_tab(index);
        }
        if add_tab {
            self.add_tab();
        }

        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(palette.toolbar)
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show(ctx, |ui| {
                let visuals = ui.visuals_mut();
                visuals.override_text_color = Some(egui::Color32::WHITE);
                visuals.widgets.inactive.bg_fill = palette.control;
                visuals.widgets.hovered.bg_fill = palette.control_hover;
                visuals.widgets.active.bg_fill = palette.control_active;
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        egui::Color32::WHITE,
                        egui::RichText::new("A")
                            .size(21.0)
                            .strong()
                            .background_color(egui::Color32::from_rgb(204, 0, 0)),
                    );
                    ui.label(egui::RichText::new("PDF Split & Print").strong());
                    ui.separator();
                    if ui.button("Open").on_hover_text("Open a PDF file").clicked() {
                        self.open_dialog();
                    }
                    egui::ComboBox::from_id_salt("recent-files")
                        .selected_text("Recent ▾")
                        .show_ui(ui, |ui| {
                            for path in self.config.recent_files.clone() {
                                if ui.selectable_label(false, &path).clicked() {
                                    self.open_path(PathBuf::from(path));
                                }
                            }
                            if !self.config.recent_files.is_empty() {
                                ui.separator();
                                if ui.button("Clear recent files").clicked() {
                                    self.config.recent_files.clear();
                                    self.persist_config();
                                }
                            }
                        });
                    if ui.button("Re-analyze").clicked() {
                        self.reanalyze();
                    }
                    if self.analysis_progress.is_some() && ui.button("Cancel analysis").clicked() {
                        self.cancel_analysis();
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
                    if ui.button("Open Color PDF").clicked() {
                        self.open_pages_in_default_viewer(Some(true));
                    }
                    if ui.button("Open B/W PDF").clicked() {
                        self.open_pages_in_default_viewer(Some(false));
                    }
                    if ui.button("Merge PDF").clicked() {
                        self.merge_document();
                    }
                    if ui.button("Print Both").clicked() {
                        self.print_mode = "Both".into();
                        self.open_print_dialog();
                    }
                    if ui.button("Settings").clicked() {
                        self.open_settings();
                    }
                    let theme_label = if dark_mode { "Light mode" } else { "Dark mode" };
                    if ui
                        .button(theme_label)
                        .on_hover_text("Switch between light and dark appearance")
                        .clicked()
                    {
                        self.config.dark_mode = !self.config.dark_mode;
                        self.persist_config();
                    }
                    if ui.button("Help  F1").clicked() {
                        self.help_open = true;
                    }
                    if let Some((current, total)) = self.analysis_progress {
                        let fraction = if total == 0 {
                            0.0
                        } else {
                            current as f32 / total as f32
                        };
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(100.0)
                                .text(format!("{current}/{total}")),
                        );
                    }
                });
            });

        egui::TopBottomPanel::top("detection-toolbar")
            .frame(
                egui::Frame::new()
                    .fill(palette.detection_toolbar)
                    .inner_margin(egui::Margin::symmetric(10, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Detect").strong());
                    for preset in ["Loose", "Normal", "Strict", "Chart"] {
                        if ui.button(preset).clicked() {
                            self.apply_preset(preset);
                        }
                    }
                    ui.separator();
                    ui.label("Sat:");
                    ui.add(
                        egui::Slider::new(&mut self.detection.saturation_threshold, 0.04..=0.30)
                            .step_by(0.01)
                            .show_value(true),
                    );
                    ui.label("Px%:");
                    let mut ratio_percent = self.detection.pixel_ratio_threshold * 100.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut ratio_percent, 0.1..=5.0)
                                .step_by(0.1)
                                .show_value(true),
                        )
                        .changed()
                    {
                        self.detection.pixel_ratio_threshold = ratio_percent / 100.0;
                    }
                    if ui.button("Apply").clicked() {
                        self.reanalyze();
                    }
                    ui.separator();
                    ui.label("Zoom");
                    for level in ["XS", "S", "M", "L", "XL"] {
                        if ui
                            .selectable_label(self.zoom_level == level, level)
                            .clicked()
                        {
                            self.zoom_level = level.into();
                        }
                    }
                    ui.separator();
                    ui.label("View");
                    for mode in ["Grid", "List"] {
                        if ui.selectable_label(self.view_mode == mode, mode).clicked() {
                            self.view_mode = mode.into();
                        }
                    }
                    ui.separator();
                    if ui.button("Undo  Ctrl+Z").clicked() {
                        self.undo();
                    }
                });
            });

        let visible_count = self
            .pages
            .iter()
            .filter(|page| !self.deleted.contains(&page.source_index))
            .count();
        let color_count = self
            .pages
            .iter()
            .filter(|page| page.is_color && !self.deleted.contains(&page.source_index))
            .count();
        let bw_count = visible_count.saturating_sub(color_count);
        let estimate = self
            .pricing
            .calculate(color_count, bw_count, self.binding_type.as_str());

        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(palette.panel)
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&self.status).weak());
                    if let Some(error) = &self.error {
                        let error_color = if dark_mode {
                            egui::Color32::from_rgb(255, 135, 135)
                        } else {
                            egui::Color32::DARK_RED
                        };
                        ui.colored_label(error_color, error);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(egui::RichText::new(format!("₹{estimate:.2}")).strong())
                            .on_hover_text("View detailed bill")
                            .clicked()
                        {
                            self.bill_open = true;
                        }
                        ui.label("Amount");
                        ui.separator();
                        ui.colored_label(
                            egui::Color32::from_rgb(20, 115, 230),
                            format!("B/W: {bw_count}p"),
                        );
                        ui.label("|");
                        ui.colored_label(
                            egui::Color32::from_rgb(204, 0, 0),
                            format!("Color: {color_count}p"),
                        );
                        ui.label("|");
                        ui.label(format!("Total: {visible_count}p"));
                    });
                });
            });

        let mut drop_target = None;
        let mut page_action = None;
        let mut range_action = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(egui::Margin::symmetric(2, 0)),
            )
            .show(ctx, |ui| {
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

            ui.horizontal(|ui| {
                ui.label(format!(
                    "Document: {}",
                    self.source_path
                        .as_deref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default()
                ));
                ui.separator();
                ui.label(format!("Selected: {}", self.selected.len()));
            });
            ui.separator();

            let color_price = self.pricing.calculate(color_count, 0, "None");
            let bw_price = self.pricing.calculate(0, bw_count, "None");
            let content_height = ui.available_height();
            let total_width = ui.available_width();
            let center_width = 200.0_f32;
            let column_gap = 6.0_f32;
            let panel_width = ((total_width - center_width - column_gap * 2.0) / 2.0).max(120.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(panel_width, content_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        Self::render_page_panel(
                                            ctx,
                                            ui,
                                            &self.pages,
                                            &mut self.selected,
                                            &mut self.last_selected[0],
                                            &mut self.textures,
                                            true,
                                            &self.deleted,
                                            &mut self.preview_page,
                                            &self.zoom_level,
                                            &self.view_mode,
                                            &mut self.dragging_page,
                                            &mut drop_target,
                                            &mut page_action,
                                            &mut self.range_input[0],
                                            &mut range_action,
                                            color_price,
                                            self.jump_target,
                                            palette,
                                        );
                    },
                );
                ui.add_space(column_gap);
                ui.allocate_ui_with_layout(
                    egui::vec2(center_width, content_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette.panel)
                            .stroke(egui::Stroke::new(1.0_f32, palette.border))
                            .inner_margin(egui::Margin::symmetric(8, 8))
                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.heading("Tools");
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        ui.label(egui::RichText::new(format!("{} selected", self.selected.len())).weak());
                                                    });
                                                });
                                                ui.separator();
                                                egui::ScrollArea::vertical()
                                                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                                                    .show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                                                    ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
                                                    ui.spacing_mut().interact_size.y = 28.0;
                                                    ui.style_mut()
                                                        .text_styles
                                                        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
                                                    ui.style_mut()
                                                        .text_styles
                                                        .insert(egui::TextStyle::Button, egui::FontId::proportional(12.0));
                                                    let narrow_sidebar = ui.available_width() < 160.0;
                                                    ui.label(
                                                        egui::RichText::new("Move pages")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    if ui
                                                        .add_sized(
                                                            [ui.available_width(), 22.0],
                                                            egui::Button::new(
                                                                egui::RichText::new(if narrow_sidebar {
                                                                    "→ Color"
                                                                } else {
                                                                    "Move → Color"
                                                                })
                                                                .color(egui::Color32::WHITE),
                                                            )
                                                            .fill(egui::Color32::from_rgb(204, 0, 0))
                                                            .stroke(egui::Stroke::NONE),
                                                        )
                                                        .on_hover_text("Move selected pages to the Color panel")
                                                        .clicked()
                                                    {
                                                        self.reclassify_selected(true);
                                                    }
                                                    if ui
                                                        .add_sized(
                                                            [ui.available_width(), 22.0],
                                                            egui::Button::new(
                                                                egui::RichText::new(if narrow_sidebar {
                                                                    "→ B/W"
                                                                } else {
                                                                    "Move → B/W"
                                                                })
                                                                .color(egui::Color32::WHITE),
                                                            )
                                                            .fill(egui::Color32::from_rgb(20, 115, 230))
                                                            .stroke(egui::Stroke::NONE),
                                                        )
                                                        .on_hover_text("Move selected pages to the B/W panel")
                                                        .clicked()
                                                    {
                                                        self.reclassify_selected(false);
                                                    }
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .button(if narrow_sidebar {
                                                                "All C"
                                                            } else {
                                                                "All → Color"
                                                            })
                                                            .on_hover_text("Move all pages to Color")
                                                            .clicked()
                                                        {
                                                            self.move_all_to(true);
                                                        }
                                                        if ui
                                                            .button(if narrow_sidebar {
                                                                "All B/W"
                                                            } else {
                                                                "All → B/W"
                                                            })
                                                            .on_hover_text("Move all pages to B/W")
                                                            .clicked()
                                                        {
                                                            self.move_all_to(false);
                                                        }
                                                    });
                                
                                                    ui.separator();
                                                    ui.label(
                                                        egui::RichText::new("Edit")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    if ui.button("Undo  Ctrl+Z").clicked() {
                                                        self.undo();
                                                    }
                                                    if ui
                                                        .button(if narrow_sidebar {
                                                            "Delete"
                                                        } else {
                                                            "Delete selected"
                                                        })
                                                        .on_hover_text("Delete selected pages")
                                                        .clicked()
                                                    {
                                                        self.delete_selected();
                                                    }
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .button(if narrow_sidebar {
                                                                "Swap"
                                                            } else {
                                                                "Swap Panels"
                                                            })
                                                            .on_hover_text("Swap Color and B/W panels")
                                                            .clicked()
                                                        {
                                                            self.swap_panels();
                                                        }
                                                        if ui
                                                            .button(if narrow_sidebar { "Sort" } else { "Sort Pages" })
                                                            .on_hover_text("Sort pages by page number")
                                                            .clicked()
                                                        {
                                                            self.sort_pages();
                                                        }
                                                    });
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .button(if narrow_sidebar { "+90°" } else { "↻ +90°" })
                                                            .clicked()
                                                        {
                                                            self.rotate_selected(90);
                                                        }
                                                        if ui
                                                            .button(if narrow_sidebar {
                                                                "−90°"
                                                            } else {
                                                                "↺ −90°"
                                                            })
                                                            .clicked()
                                                        {
                                                            self.rotate_selected(-90);
                                                        }
                                                    });
                                                    ui.horizontal(|ui| {
                                                        if ui.button("180°").clicked() {
                                                            self.rotate_selected(180);
                                                        }
                                                        if ui.button("Reset").clicked() {
                                                            self.reset_selected_rotation();
                                                        }
                                                    });
                                                    if ui
                                                        .button(if narrow_sidebar {
                                                            "Select"
                                                        } else {
                                                            "Select All"
                                                        })
                                                        .clicked()
                                                    {
                                                        self.select_all();
                                                    }
                                                    if ui
                                                        .button(if narrow_sidebar {
                                                            "Clear"
                                                        } else {
                                                            "Clear Selection"
                                                        })
                                                        .clicked()
                                                    {
                                                        self.selected.clear();
                                                    }
                                
                                                    ui.separator();
                                                    ui.label(
                                                        egui::RichText::new("Jump to page")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    ui.horizontal(|ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(&mut self.jump_input)
                                                                .desired_width(55.0)
                                                                .hint_text("Page"),
                                                        );
                                                        if ui.button("Go").clicked() {
                                                            self.jump_to_page();
                                                        }
                                                    });
                                
                                                    ui.separator();
                                                    ui.label(
                                                        egui::RichText::new("Print")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    if ui.button("Color Only").clicked() {
                                                        self.print_mode = "Color only".into();
                                                        self.open_print_dialog();
                                                    }
                                                    if ui.button("B/W Only").clicked() {
                                                        self.print_mode = "B/W only".into();
                                                        self.open_print_dialog();
                                                    }
                                                    if ui
                                                        .button("Print Both")
                                                        .on_hover_text("Print both panels (Ctrl+P)")
                                                        .clicked()
                                                    {
                                                        self.print_mode = "Both".into();
                                                        self.open_print_dialog();
                                                    }
                                
                                                    ui.separator();
                                                    ui.label(
                                                        egui::RichText::new("Paper type")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    egui::ComboBox::from_id_salt("paper-type")
                                                        .selected_text(&self.pricing.active_mode)
                                                        .width(ui.available_width())
                                                        .show_ui(ui, |ui| {
                                                            for name in self.pricing.modes.keys() {
                                                                ui.selectable_value(
                                                                    &mut self.pricing.active_mode,
                                                                    name.clone(),
                                                                    name,
                                                                );
                                                            }
                                                        });
                                                    if ui
                                                        .button(if narrow_sidebar {
                                                            "Prices"
                                                        } else {
                                                            "Manage price modes"
                                                        })
                                                        .on_hover_text("Manage price modes")
                                                        .clicked()
                                                    {
                                                        self.open_price_editor();
                                                    }
                                
                                                    ui.separator();
                                                    ui.label(
                                                        egui::RichText::new("Binding")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    egui::ComboBox::from_id_salt("binding-type")
                                                        .selected_text(&self.binding_type)
                                                        .width(ui.available_width())
                                                        .show_ui(ui, |ui| {
                                                            for name in self.pricing.binding_prices.keys() {
                                                                ui.selectable_value(&mut self.binding_type, name.clone(), name);
                                                            }
                                                        });
                                                    if ui
                                                        .button(if narrow_sidebar {
                                                            "Prices"
                                                        } else {
                                                            "Binding prices"
                                                        })
                                                        .on_hover_text("Edit binding prices")
                                                        .clicked()
                                                    {
                                                        self.open_binding_editor();
                                                    }
                                
                                                    ui.separator();
                                                    ui.label(
                                                        egui::RichText::new("Open in viewer")
                                                            .size(11.0)
                                                            .strong()
                                                            .color(palette.muted),
                                                    );
                                                    if ui
                                                        .button(if narrow_sidebar {
                                                            "Open both"
                                                        } else {
                                                            "Open both PDFs"
                                                        })
                                                        .clicked()
                                                    {
                                                        self.open_pages_in_default_viewer(None);
                                                    }
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .button(if narrow_sidebar {
                                                                "Color"
                                                            } else {
                                                                "Open Color"
                                                            })
                                                            .clicked()
                                                        {
                                                            self.open_pages_in_default_viewer(Some(true));
                                                        }
                                                        if ui
                                                            .button(if narrow_sidebar { "B/W" } else { "Open B/W" })
                                                            .clicked()
                                                        {
                                                            self.open_pages_in_default_viewer(Some(false));
                                                        }
                                                    });
                                                    if ui.button("Close PDF").clicked() {
                                                        self.request_close_tab(self.active_tab);
                                                    }
                                                });
                                            });
                    },
                );
                ui.add_space(column_gap);
                ui.allocate_ui_with_layout(
                    egui::vec2(panel_width, content_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        Self::render_page_panel(
                                            ctx,
                                            ui,
                                            &self.pages,
                                            &mut self.selected,
                                            &mut self.last_selected[1],
                                            &mut self.textures,
                                            false,
                                            &self.deleted,
                                            &mut self.preview_page,
                                            &self.zoom_level,
                                            &self.view_mode,
                                            &mut self.dragging_page,
                                            &mut drop_target,
                                            &mut page_action,
                                            &mut self.range_input[1],
                                            &mut range_action,
                                            bw_price,
                                            self.jump_target,
                                            palette,
                                        );
                    },
                );
            });
            self.jump_target = None;
        });
        if let Some(color) = range_action {
            self.select_range(color);
        }
        let pointer_released = ctx.input(|input| input.pointer.any_released());
        if pointer_released {
            if let (Some((dragged_page, from_color)), Some(to_color)) =
                (self.dragging_page.take(), drop_target)
            {
                if from_color != to_color {
                    if !self.selected.contains(&dragged_page) {
                        self.selected.clear();
                        self.selected.insert(dragged_page);
                    } else {
                        self.selected.retain(|index| {
                            self.pages.iter().any(|page| {
                                page.source_index == *index && page.is_color == from_color
                            })
                        });
                    }
                    self.reclassify_selected(to_color);
                }
            }
            self.dragging_page = None;
        }
        if let Some(action) = page_action {
            match action {
                PageContextAction::Preview(index) => self.preview_page = Some(index),
                PageContextAction::Move(index, color) => {
                    let source_color = self
                        .pages
                        .iter()
                        .find(|page| page.source_index == index)
                        .map(|page| page.is_color)
                        .unwrap_or(!color);
                    if !self.selected.contains(&index) {
                        self.selected.clear();
                        self.selected.insert(index);
                    } else {
                        self.selected.retain(|selected_index| {
                            self.pages.iter().any(|page| {
                                page.source_index == *selected_index
                                    && page.is_color == source_color
                            })
                        });
                    }
                    self.reclassify_selected(color);
                }
                PageContextAction::Rotate(index, degrees) => {
                    if !self.selected.contains(&index) {
                        self.selected.clear();
                        self.selected.insert(index);
                    }
                    self.rotate_selected(degrees);
                }
                PageContextAction::ResetRotation(index) => {
                    if !self.selected.contains(&index) {
                        self.selected.clear();
                        self.selected.insert(index);
                    }
                    self.reset_selected_rotation();
                }
                PageContextAction::Delete(index) => {
                    if !self.selected.contains(&index) {
                        self.selected.clear();
                        self.selected.insert(index);
                    }
                    self.delete_selected();
                }
                PageContextAction::SelectAll(color) => {
                    self.selected.extend(
                        self.pages
                            .iter()
                            .filter(|page| {
                                page.is_color == color && !self.deleted.contains(&page.source_index)
                            })
                            .map(|page| page.source_index),
                    );
                }
                PageContextAction::DeselectAll(color) => {
                    let panel_indices: HashSet<usize> = self
                        .pages
                        .iter()
                        .filter(|page| page.is_color == color)
                        .map(|page| page.source_index)
                        .collect();
                    self.selected.retain(|index| !panel_indices.contains(index));
                    self.last_selected[usize::from(!color)] = None;
                }
            }
        }
        self.show_preview(ctx);
        self.show_dialogs(ctx);
        self.show_print_dialog(ctx);
    }
}

impl Drop for PdfSplitterApp {
    fn drop(&mut self) {
        for cancel in self.analysis_cancels.values() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.config.detection = self.detection;
        self.config.pricing = self.pricing.clone();
        self.config.default_binding = self.binding_type.clone();
        self.config.zoom_level = self.zoom_level.clone();
        self.config.view_mode = self.view_mode.clone();
        let _ = self.config.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(source_index: usize, is_color: bool) -> PageInfo {
        PageInfo {
            source_index,
            is_color,
            color_percent: 0.0,
            ink_percent: 0.0,
            manually_classified: false,
            rotation_degrees: 0,
            thumbnail_rgba: Vec::new(),
            thumbnail_width: 0,
            thumbnail_height: 0,
        }
    }

    #[test]
    fn switching_tabs_restores_document_classification_and_selection() {
        let mut app = PdfSplitterApp::default();
        app.source_path = Some(PathBuf::from("first.pdf"));
        app.pages = vec![page(0, true), page(1, false)];
        app.selected.insert(1);
        app.range_input[0] = "1-2".into();
        app.sync_active_tab();

        app.add_tab();
        app.source_path = Some(PathBuf::from("second.pdf"));
        app.pages = vec![page(0, false)];
        app.sync_active_tab();

        app.switch_tab(0);
        assert_eq!(app.source_path, Some(PathBuf::from("first.pdf")));
        assert!(app.pages[0].is_color);
        assert!(app.selected.contains(&1));
        assert_eq!(app.range_input[0], "1-2");

        app.switch_tab(1);
        assert_eq!(app.source_path, Some(PathBuf::from("second.pdf")));
        assert!(!app.pages[0].is_color);
    }

    #[test]
    fn selecting_a_panel_range_preserves_selection_in_the_other_panel() {
        let mut app = PdfSplitterApp::default();
        app.pages = vec![page(0, true), page(1, false), page(2, true), page(3, false)];
        app.selected.insert(1);
        app.selected.insert(2);
        app.range_input[0] = "1-3".into();

        app.select_range(true);

        assert_eq!(app.selected, [0, 1, 2].into_iter().collect());
        assert!(app.range_input[0].is_empty());
    }

    #[test]
    fn cancelling_settings_restores_all_default_controls() {
        let mut app = PdfSplitterApp::default();
        let defaults = app.config.clone();
        app.open_settings();
        app.config.default_paper = "Letter".into();
        app.config.detection_quality = 1.0;
        app.config.zoom_level = "XL".into();
        app.config.view_mode = "List".into();
        app.zoom_level = "XL".into();
        app.view_mode = "List".into();
        app.pricing.active_mode = "Custom".into();

        app.cancel_settings();

        assert_eq!(app.config.default_paper, defaults.default_paper);
        assert_eq!(app.config.detection_quality, defaults.detection_quality);
        assert_eq!(app.zoom_level, defaults.zoom_level);
        assert_eq!(app.view_mode, defaults.view_mode);
        assert_eq!(app.pricing.active_mode, defaults.pricing.active_mode);
        assert!(!app.settings_open);
    }

    #[test]
    fn page_grid_reduces_columns_as_panel_width_shrinks() {
        assert_eq!(responsive_grid_columns(600.0, 150.0, 3), 3);
        assert_eq!(responsive_grid_columns(400.0, 150.0, 3), 2);
        assert_eq!(responsive_grid_columns(200.0, 150.0, 3), 1);
    }

    #[test]
    fn closing_active_tab_restores_the_remaining_document() {
        let mut app = PdfSplitterApp::default();
        app.source_path = Some(PathBuf::from("first.pdf"));
        app.pages = vec![page(0, true)];
        app.sync_active_tab();
        app.add_tab();
        app.source_path = Some(PathBuf::from("second.pdf"));
        app.sync_active_tab();

        app.remove_tab(1);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 0);
        assert_eq!(app.source_path, Some(PathBuf::from("first.pdf")));
        assert!(app.pages[0].is_color);
    }
}
