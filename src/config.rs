use crate::detection::DetectionSettings;
use crate::pricing::{PriceMode, PricingSettings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    pub zoom_level: String,
    pub view_mode: String,
    pub dark_mode: bool,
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
            zoom_level: "M".into(),
            view_mode: "Grid".into(),
            dark_mode: false,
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
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(value) = serde_json::from_str::<Value>(&contents) else {
            return Self::default();
        };

        // Load the Rust schema directly when this is already a Rust config.
        if value.get("detection").is_some() || value.get("pricing").is_some() {
            return serde_json::from_value(value).unwrap_or_default();
        }

        // Migrate the original Python v4 JSON layout without discarding user
        // prices, binding bands, recent files, or print defaults.
        Self::from_python_v4(&value)
    }

    fn from_python_v4(root: &Value) -> Self {
        let mut config = Self::default();

        if let Some(value) = root.get("sat").and_then(Value::as_f64) {
            config.detection.saturation_threshold = value as f32;
        }
        if let Some(value) = root.get("px").and_then(Value::as_f64) {
            config.detection.pixel_ratio_threshold = value as f32 / 100.0;
        }
        if let Some(recent) = root.get("recent").and_then(Value::as_array) {
            config.recent_files = recent
                .iter()
                .filter_map(Value::as_str)
                .take(8)
                .map(str::to_string)
                .collect();
        }

        let Some(settings) = root.get("settings") else {
            return config;
        };

        if let Some(value) = settings.get("print_dpi").and_then(Value::as_u64) {
            config.print_dpi = value as u32;
        }
        if let Some(value) = settings.get("cleanup_delay").and_then(Value::as_u64) {
            config.cleanup_delay_seconds = value;
        }
        if let Some(value) = settings.get("detection_quality").and_then(Value::as_f64) {
            config.detection_quality = value as f32;
        }
        if let Some(value) = settings.get("preview_quality").and_then(Value::as_f64) {
            config.preview_quality = value as f32;
        }
        if let Some(value) = settings.get("default_paper").and_then(Value::as_str) {
            config.default_paper = value.to_string();
        }
        if let Some(value) = settings.get("default_orientation").and_then(Value::as_str) {
            config.default_orientation = value.to_string();
        }
        if let Some(value) = settings.get("default_scale").and_then(Value::as_str) {
            config.default_scale = value.to_string();
        }
        if let Some(value) = settings.get("grayscale_bw").and_then(Value::as_bool) {
            config.grayscale_bw = value;
        }
        if let Some(value) = settings.get("auto_save_settings").and_then(Value::as_bool) {
            config.auto_save_settings = value;
        }
        if let Some(value) = settings.get("default_binding").and_then(Value::as_str) {
            config.default_binding = value.to_string();
        }

        if let Some(value) = settings.get("color_price").and_then(Value::as_f64) {
            if let Some(mode) = config.pricing.modes.get_mut("Regular Paper") {
                mode.color_price = value;
            }
        }
        if let Some(value) = settings.get("bw_price_first_10").and_then(Value::as_f64) {
            if let Some(mode) = config.pricing.modes.get_mut("Regular Paper") {
                mode.bw_price_first_10 = value;
            }
        }
        if let Some(value) = settings.get("bw_price_after_10").and_then(Value::as_f64) {
            if let Some(mode) = config.pricing.modes.get_mut("Regular Paper") {
                mode.bw_price_after_10 = value;
            }
        }

        if let Some(modes) = settings.get("price_modes").and_then(Value::as_object) {
            for (name, values) in modes {
                let defaults = PriceMode::default();
                let mode = PriceMode {
                    color_price: values
                        .get("color_price")
                        .and_then(Value::as_f64)
                        .unwrap_or(defaults.color_price),
                    bw_price_first_10: values
                        .get("bw_price_first_10")
                        .and_then(Value::as_f64)
                        .unwrap_or(defaults.bw_price_first_10),
                    bw_price_after_10: values
                        .get("bw_price_after_10")
                        .and_then(Value::as_f64)
                        .unwrap_or(defaults.bw_price_after_10),
                };
                config.pricing.modes.insert(name.clone(), mode);
            }
        }
        if let Some(active) = settings.get("active_price_mode").and_then(Value::as_str) {
            if config.pricing.modes.contains_key(active) {
                config.pricing.active_mode = active.to_string();
            }
        }

        if let Some(types) = settings.get("binding_types").and_then(Value::as_object) {
            let ranges = ["1-50", "51-100", "101-150", "151-200", "201-250"];
            for (name, values) in types {
                let mut prices = [0.0; 5];
                for (index, range) in ranges.iter().enumerate() {
                    prices[index] = values.get(*range).and_then(Value::as_f64).unwrap_or(0.0);
                }
                config.pricing.binding_prices.insert(name.clone(), prices);
            }
        }

        config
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_mode_setting_defaults_off_and_round_trips() {
        let legacy: AppConfig = serde_json::from_str("{}").unwrap();
        assert!(!legacy.dark_mode);

        let mut config = AppConfig::default();
        config.dark_mode = true;
        let restored: AppConfig =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert!(restored.dark_mode);
    }

    #[test]
    fn migrates_original_python_price_modes_and_binding_bands() {
        let old: Value = serde_json::from_str(
            r#"{
            "sat": 0.12,
            "px": 0.5,
            "recent": ["one.pdf"],
            "settings": {
                "active_price_mode": "Photo Paper",
                "price_modes": {
                    "Photo Paper": {
                        "color_price": 35.0,
                        "bw_price_first_10": 8.0,
                        "bw_price_after_10": 7.0
                    }
                },
                "binding_types": {
                    "Spiral Binding": {
                        "1-50": 60.0,
                        "51-100": 90.0,
                        "101-150": 120.0,
                        "151-200": 150.0,
                        "201-250": 180.0
                    }
                }
            }
        }"#,
        )
        .unwrap();

        let config = AppConfig::from_python_v4(&old);
        assert_eq!(config.detection.pixel_ratio_threshold, 0.005);
        assert_eq!(config.pricing.active_mode, "Photo Paper");
        assert_eq!(config.pricing.binding_cost(220, "Spiral Binding"), 180.0);
        assert_eq!(config.recent_files, vec!["one.pdf".to_string()]);
    }
}
