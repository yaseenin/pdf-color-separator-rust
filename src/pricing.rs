use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PriceMode {
    pub color_price: f64,
    pub bw_price_first_10: f64,
    pub bw_price_after_10: f64,
}

impl Default for PriceMode {
    fn default() -> Self {
        Self {
            color_price: 15.0,
            bw_price_first_10: 3.0,
            bw_price_after_10: 2.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PricingSettings {
    pub active_mode: String,
    pub modes: BTreeMap<String, PriceMode>,
    pub binding_prices: BTreeMap<String, [f64; 5]>,
}

impl Default for PricingSettings {
    fn default() -> Self {
        let mut modes = BTreeMap::new();
        modes.insert("Regular Paper".into(), PriceMode::default());
        modes.insert(
            "Specialty Paper".into(),
            PriceMode {
                color_price: 25.0,
                bw_price_first_10: 5.0,
                bw_price_after_10: 4.0,
            },
        );
        modes.insert(
            "Photo Paper".into(),
            PriceMode {
                color_price: 35.0,
                bw_price_first_10: 8.0,
                bw_price_after_10: 7.0,
            },
        );

        let mut binding_prices = BTreeMap::new();
        binding_prices.insert("None".into(), [0.0; 5]);
        binding_prices.insert("Soft Binding".into(), [50.0, 75.0, 100.0, 125.0, 150.0]);
        binding_prices.insert("Spiral Binding".into(), [60.0, 90.0, 120.0, 150.0, 180.0]);
        binding_prices.insert("Hard Binding".into(), [100.0, 150.0, 200.0, 250.0, 300.0]);
        binding_prices.insert("Perfect Binding".into(), [80.0, 120.0, 160.0, 200.0, 240.0]);

        Self {
            active_mode: "Regular Paper".into(),
            modes,
            binding_prices,
        }
    }
}

impl PricingSettings {
    pub fn calculate(&self, color_pages: usize, bw_pages: usize, binding_type: &str) -> f64 {
        let mode = self
            .modes
            .get(&self.active_mode)
            .cloned()
            .unwrap_or_default();
        let bw_first = bw_pages.min(10);
        let bw_after = bw_pages.saturating_sub(10);
        color_pages as f64 * mode.color_price
            + bw_first as f64 * mode.bw_price_first_10
            + bw_after as f64 * mode.bw_price_after_10
            + self.binding_cost(color_pages + bw_pages, binding_type)
    }

    /// Preserves the original five page bands, including the 201+ final band.
    pub fn binding_cost(&self, total_pages: usize, binding_type: &str) -> f64 {
        if binding_type == "None" || total_pages == 0 {
            return 0.0;
        }
        let band = match total_pages {
            1..=50 => 0,
            51..=100 => 1,
            101..=150 => 2,
            151..=200 => 3,
            _ => 4,
        };
        self.binding_prices
            .get(binding_type)
            .map(|prices| prices[band])
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_regular_pricing_matches_original_tiers() {
        let settings = PricingSettings::default();
        assert_eq!(settings.calculate(2, 12, "None"), 64.0);
    }

    #[test]
    fn binding_uses_original_page_bands() {
        let settings = PricingSettings::default();
        assert_eq!(settings.binding_cost(250, "Spiral Binding"), 180.0);
        assert_eq!(settings.binding_cost(251, "Spiral Binding"), 180.0);
    }

    #[test]
    fn total_includes_cost_for_the_selected_binding_type() {
        let settings = PricingSettings::default();
        assert_eq!(settings.calculate(0, 20, "Soft Binding"), 100.0);
    }
}
