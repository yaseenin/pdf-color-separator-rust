use image::RgbImage;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetectionSettings {
    pub saturation_threshold: f32,
    pub pixel_ratio_threshold: f32,
    pub sample_step: usize,
}

impl Default for DetectionSettings {
    fn default() -> Self {
        Self {
            saturation_threshold: 0.12,
            pixel_ratio_threshold: 0.005,
            sample_step: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectionResult {
    pub is_color: bool,
    pub color_percent: f32,
    pub ink_percent: f32,
}

/// Port of the original Python detect_color() routine.
pub fn detect_color(image: &RgbImage, settings: DetectionSettings) -> DetectionResult {
    let step = settings.sample_step.max(1);
    let mut color_pixels: u64 = 0;
    let mut ink_pixels: u64 = 0;
    let mut total: u64 = 0;

    for y in (0..image.height()).step_by(step) {
        for x in (0..image.width()).step_by(step) {
            let pixel = image.get_pixel(x, y).0;
            let r = pixel[0] as u32;
            let g = pixel[1] as u32;
            let b = pixel[2] as u32;
            let maximum = r.max(g).max(b);
            let minimum = r.min(g).min(b);

            if maximum > 15
                && (maximum - minimum) as f32 / maximum.max(1) as f32
                    > settings.saturation_threshold
            {
                color_pixels += 1;
            }

            let average_brightness = (r + g + b) as f32 / 3.0;
            if average_brightness < 240.0 {
                ink_pixels += 1;
            }
            total += 1;
        }
    }

    if total == 0 {
        return DetectionResult {
            is_color: false,
            color_percent: 0.0,
            ink_percent: 0.0,
        };
    }

    let color_ratio = color_pixels as f32 / total as f32;
    let ink_ratio = ink_pixels as f32 / total as f32;

    DetectionResult {
        is_color: color_ratio > settings.pixel_ratio_threshold,
        color_percent: (color_ratio * 100.0 * 10.0).round() / 10.0,
        ink_percent: (ink_ratio * 100.0 * 10.0).round() / 10.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_page_is_bw_with_zero_ink() {
        let image = RgbImage::from_pixel(32, 32, image::Rgb([255, 255, 255]));
        let result = detect_color(&image, DetectionSettings::default());
        assert!(!result.is_color);
        assert_eq!(result.color_percent, 0.0);
        assert_eq!(result.ink_percent, 0.0);
    }

    #[test]
    fn saturated_blue_pixels_are_detected() {
        let image = RgbImage::from_pixel(32, 32, image::Rgb([0, 0, 255]));
        let result = detect_color(&image, DetectionSettings::default());
        assert!(result.is_color);
        assert_eq!(result.color_percent, 100.0);
    }

    #[test]
    fn gray_ink_is_not_color_but_counts_as_ink() {
        let image = RgbImage::from_pixel(32, 32, image::Rgb([80, 80, 80]));
        let result = detect_color(&image, DetectionSettings::default());
        assert!(!result.is_color);
        assert_eq!(result.ink_percent, 100.0);
    }
}
