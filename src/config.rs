use crate::detection::DetectionSettings;
use crate::pricing::PricingSettings;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub detection: DetectionSettings,
    pub pricing: PricingSettings,
    pub recent_files: Vec<String>,
    pub print_dpi: u32,
    pub cleanup_delay_seconds: u64,
    pub detection_quality: f32,
    pub preview_quality: f32,
    pub default_paper: String,
    pub default_orientation: String,
    pub default_scale: String,
    pub grayscale_bw: bool,
    pub auto_save_settings: bool,
    pub default_binding: String,
    pub binding_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            detection: DetectionSettings::default(),
            pricing: PricingSettings::default(),
            recent_files: Vec::new(),
            print_dpi: 300,
            cleanup_delay_seconds: 45,
            detection_quality: 0.3,
            preview_quality: 1.5,
            default_paper: "A4 (210×297mm)".into(),
            default_orientation: "Portrait".into(),
            default_scale: "Fit to Page".into(),
            grayscale_bw: true,
            auto_save_settings: true,
            default_binding: "None".into(),
            binding_enabled: false,
        }
    }
}

impl AppConfig {
    pub fn path() -> PathBuf {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        home.join(".pdf_splitter_v4.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        match fs::read_to_string(path) {
            Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn remember_file(&mut self, path: &str) {
        self.recent_files.retain(|item| item != path);
        self.recent_files.insert(0, path.to_string());
        self.recent_files.truncate(8);
    }
}
