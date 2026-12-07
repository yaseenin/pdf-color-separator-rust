use anyhow::{anyhow, Context, Result};
use image::{imageops, RgbImage};
use lopdf::{Document as PdfObjectDocument, Object};
use std::collections::HashMap;
use pdfium_render::prelude::*;
use std::path::Path;

use crate::detection::{detect_color, DetectionSettings};

#[derive(Debug, Clone)]
pub struct PageInfo {
    /// Zero-based page index in the original source PDF.
    pub source_index: usize,
    pub is_color: bool,
    pub color_percent: f32,
    pub ink_percent: f32,
    pub manually_classified: bool,
    pub rotation_degrees: i32,
    pub thumbnail_rgba: Vec<u8>,
    pub thumbnail_width: usize,
    pub thumbnail_height: usize,
}

pub fn analyze_pdf(path: &Path, settings: DetectionSettings, detection_quality: f32) -> Result<Vec<PageInfo>> {
    use std::sync::atomic::AtomicBool;
    analyze_pdf_with_progress(path, settings, detection_quality, &AtomicBool::new(false), |_, _| {})
}

pub fn analyze_pdf_with_progress<F>(
    path: &Path,
    settings: DetectionSettings,
    detection_quality: f32,
    cancelled: &std::sync::atomic::AtomicBool,
    mut progress: F,
) -> Result<Vec<PageInfo>>
where
    F: FnMut(usize, usize),
{
    use std::sync::atomic::Ordering;

    let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path("./"))
        .or_else(|_| Pdfium::bind_to_system_library())
        .map_err(|e| anyhow!("Could not load PDFium. Place pdfium.dll beside the app. Details: {e}"))?;
    let pdfium = Pdfium::new(bindings);
    let document = pdfium.load_pdf_from_file(path, None)
        .with_context(|| format!("Could not open PDF: {}", path.display()))?;

    let total = document.pages().len() as usize;
    let mut result = Vec::with_capacity(total);
    for (index, page) in document.pages().iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(anyhow!("Analysis cancelled."));
        }
        let detection_image = page
            .render_with_config(&PdfRenderConfig::new().scale_page_by_factor(detection_quality.clamp(0.1, 1.0)))
            .with_context(|| format!("Could not render page {}", index + 1))?
            .as_image()
            .to_rgb8();

        let detected = detect_color(&detection_image, settings);
        let thumb = image::DynamicImage::ImageRgb8(imageops::thumbnail(&detection_image, 150, 200)).to_rgba8();

        result.push(PageInfo {
            source_index: index,
            is_color: detected.is_color,
            color_percent: detected.color_percent,
            ink_percent: detected.ink_percent,
            manually_classified: false,
            rotation_degrees: 0,
            thumbnail_rgba: thumb.as_raw().clone(),
            thumbnail_width: thumb.width() as usize,
            thumbnail_height: thumb.height() as usize,
        });
        progress(index + 1, total);
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(anyhow!("Analysis cancelled."));
    }
    Ok(result)
}

/// Writes selected original pages without rasterizing them.
/// Indices are zero-based, matching the Python application's internal numbering.
pub fn export_pages(
    source: &Path,
    selected_indices: &[usize],
    rotations: &HashMap<usize, i32>,
    output: &Path,
) -> Result<()> {
    if selected_indices.is_empty() { return Err(anyhow!("There are no pages to export.")); }

    let mut document = PdfObjectDocument::load(source)
        .with_context(|| format!("Could not read source PDF: {}", source.display()))?;
    let page_count = document.get_pages().len();

    let mut selected: Vec<usize> = selected_indices.iter().copied()
        .filter(|index| *index < page_count).collect();
    selected.sort_unstable();
    selected.dedup();
    if selected.is_empty() { return Err(anyhow!("None of the selected pages exist in the source PDF.")); }

    // Apply user rotations to the original page objects before removing
    // unselected pages. This keeps the output vector-based.
    for (source_index, degrees) in rotations {
        let normalized = degrees.rem_euclid(360);
        if normalized != 0 && *source_index < page_count {
            let page_number = (*source_index + 1) as u32;
            if let Some(page_id) = document.get_pages().get(&page_number).copied() {
                document.get_dictionary_mut(page_id)?.set("Rotate", Object::Integer(normalized as i64));
            }
        }
    }

    let keep: std::collections::BTreeSet<u32> =
        selected.iter().map(|index| (*index + 1) as u32).collect();
    let remove: Vec<u32> = (1..=page_count as u32)
        .filter(|page_number| !keep.contains(page_number)).collect();

    if !remove.is_empty() {
        document.delete_pages(&remove);
        document.prune_objects();
    }
    document.save(output)
        .with_context(|| format!("Could not save output PDF: {}", output.display()))?;
    Ok(())
}

pub fn render_page_preview(path: &Path, page_index: usize, target_width: i32) -> Result<RgbImage> {
    let pdfium = Pdfium::default();
    let document = pdfium.load_pdf_from_file(path, None)?;
    let pdfium_page_index = u16::try_from(page_index)
        .context("Page index exceeds PDFium's supported range")?;
    let page = document.pages().get(pdfium_page_index)
        .with_context(|| format!("Page {} does not exist", page_index + 1))?;
    let image = page.render_with_config(&PdfRenderConfig::new().set_target_width(target_width))
        .context("Could not render page preview")?
        .as_image()
        .to_rgb8();
    Ok(image)
}
