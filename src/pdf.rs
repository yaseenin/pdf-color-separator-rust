use anyhow::{anyhow, Context, Result};
use image::{imageops, RgbImage};
use lopdf::{Document as PdfObjectDocument, Object};
use pdfium_render::prelude::*;
use std::collections::HashMap;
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

pub fn analyze_pdf(
    path: &Path,
    settings: DetectionSettings,
    detection_quality: f32,
) -> Result<Vec<PageInfo>> {
    use std::sync::atomic::AtomicBool;
    analyze_pdf_with_progress(
        path,
        settings,
        detection_quality,
        None,
        &AtomicBool::new(false),
        |_, _| {},
    )
}

pub fn analyze_pdf_with_progress<F>(
    path: &Path,
    settings: DetectionSettings,
    detection_quality: f32,
    password: Option<&str>,
    cancelled: &std::sync::atomic::AtomicBool,
    mut progress: F,
) -> Result<Vec<PageInfo>>
where
    F: FnMut(usize, usize),
{
    use std::sync::atomic::Ordering;

    let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path("./"))
        .or_else(|_| Pdfium::bind_to_system_library())
        .map_err(|e| {
            anyhow!("Could not load PDFium. Place pdfium.dll beside the app. Details: {e}")
        })?;
    let pdfium = Pdfium::new(bindings);
    let document = pdfium
        .load_pdf_from_file(path, password)
        .with_context(|| format!("Could not open PDF: {}", path.display()))?;

    let total = document.pages().len() as usize;
    let mut result = Vec::with_capacity(total);
    for (index, page) in document.pages().iter().enumerate() {
        if cancelled.load(Ordering::Relaxed) {
            return Err(anyhow!("Analysis cancelled."));
        }
        let detection_image = page
            .render_with_config(
                &PdfRenderConfig::new().scale_page_by_factor(detection_quality.clamp(0.1, 1.0)),
            )
            .with_context(|| format!("Could not render page {}", index + 1))?
            .as_image()
            .to_rgb8();

        let detected = detect_color(&detection_image, settings);
        let thumb = image::DynamicImage::ImageRgb8(imageops::thumbnail(&detection_image, 150, 200))
            .to_rgba8();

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

pub fn is_password_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<PdfiumError>(),
            Some(PdfiumError::PdfiumLibraryInternalError(
                PdfiumInternalError::PasswordError
            ))
        )
    })
}

/// Writes selected original pages without rasterizing them.
/// Indices are zero-based, matching the Python application's internal numbering.
pub fn export_pages(
    source: &Path,
    selected_indices: &[usize],
    rotations: &HashMap<usize, i32>,
    output: &Path,
    password: Option<&str>,
) -> Result<()> {
    if selected_indices.is_empty() {
        return Err(anyhow!("There are no pages to export."));
    }

    let mut document = PdfObjectDocument::load(source)
        .with_context(|| format!("Could not read source PDF: {}", source.display()))?;
    if document.is_encrypted() {
        let password = password.ok_or_else(|| anyhow!("The source PDF requires a password."))?;
        document
            .decrypt(password.as_bytes())
            .context("Could not decrypt source PDF with the supplied password")?;
    }
    let page_count = document.get_pages().len();

    let mut selected: Vec<usize> = selected_indices
        .iter()
        .copied()
        .filter(|index| *index < page_count)
        .collect();
    selected.sort_unstable();
    selected.dedup();
    if selected.is_empty() {
        return Err(anyhow!(
            "None of the selected pages exist in the source PDF."
        ));
    }

    // Apply user rotations to the original page objects before removing
    // unselected pages. This keeps the output vector-based.
    for (source_index, degrees) in rotations {
        let normalized = degrees.rem_euclid(360);
        if normalized != 0 && *source_index < page_count {
            let page_number = (*source_index + 1) as u32;
            if let Some(page_id) = document.get_pages().get(&page_number).copied() {
                document
                    .get_dictionary_mut(page_id)?
                    .set("Rotate", Object::Integer(normalized as i64));
            }
        }
    }

    let keep: std::collections::BTreeSet<u32> =
        selected.iter().map(|index| (*index + 1) as u32).collect();
    let remove: Vec<u32> = (1..=page_count as u32)
        .filter(|page_number| !keep.contains(page_number))
        .collect();

    if !remove.is_empty() {
        document.delete_pages(&remove);
        document.prune_objects();
    }
    document
        .save(output)
        .with_context(|| format!("Could not save output PDF: {}", output.display()))?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct PrintLayout {
    pub paper_width_inches: f64,
    pub paper_height_inches: f64,
    pub orientation: String,
    pub scale_mode: String,
    pub custom_scale_percent: f64,
}

/// Creates a print-ready PDF using the selected physical paper size and scale mode.
/// Page content remains vector-based: the original content streams and resources are retained.
pub fn export_print_pages(
    source: &Path,
    selected_indices: &[usize],
    rotations: &HashMap<usize, i32>,
    output: &Path,
    layout: &PrintLayout,
    password: Option<&str>,
) -> Result<()> {
    if selected_indices.is_empty() {
        return Err(anyhow!("There are no pages to print."));
    }
    if !layout.paper_width_inches.is_finite()
        || !layout.paper_height_inches.is_finite()
        || layout.paper_width_inches <= 0.0
        || layout.paper_height_inches <= 0.0
    {
        return Err(anyhow!("Paper dimensions must be positive numbers."));
    }

    fn inherited_value(
        document: &PdfObjectDocument,
        page_id: (u32, u16),
        key: &[u8],
    ) -> Result<Object> {
        let mut current = page_id;
        loop {
            let dictionary = document.get_dictionary(current)?;
            if let Ok(value) = dictionary.get(key) {
                return Ok(value.clone());
            }
            match dictionary.get(b"Parent").and_then(Object::as_reference) {
                Ok(parent) => current = parent,
                Err(_) => {
                    return Err(anyhow!(
                        "PDF page is missing required {} entry.",
                        String::from_utf8_lossy(key)
                    ))
                }
            }
        }
    }

    fn number(value: &Object) -> Result<f64> {
        match value {
            Object::Integer(value) => Ok(*value as f64),
            Object::Real(value) => Ok(*value as f64),
            _ => Err(anyhow!("PDF page box contains a non-numeric coordinate.")),
        }
    }

    fn page_box(document: &PdfObjectDocument, page_id: (u32, u16)) -> Result<[f64; 4]> {
        let value = inherited_value(document, page_id, b"MediaBox")?;
        let values = value.as_array().context("PDF MediaBox is not an array")?;
        if values.len() != 4 {
            return Err(anyhow!("PDF MediaBox must contain four coordinates."));
        }
        Ok([
            number(&values[0])?,
            number(&values[1])?,
            number(&values[2])?,
            number(&values[3])?,
        ])
    }

    let mut document = PdfObjectDocument::load(source)
        .with_context(|| format!("Could not read source PDF: {}", source.display()))?;
    if document.is_encrypted() {
        let password = password.ok_or_else(|| anyhow!("The source PDF requires a password."))?;
        document
            .decrypt(password.as_bytes())
            .context("Could not decrypt source PDF with the supplied password")?;
    }
    let page_map = document.get_pages();
    let page_count = page_map.len();
    let mut selected: Vec<usize> = selected_indices
        .iter()
        .copied()
        .filter(|index| *index < page_count)
        .collect();
    selected.sort_unstable();
    selected.dedup();
    if selected.is_empty() {
        return Err(anyhow!(
            "None of the selected pages exist in the source PDF."
        ));
    }

    let paper_width = layout.paper_width_inches * 72.0;
    let paper_height = layout.paper_height_inches * 72.0;

    for source_index in &selected {
        let page_number = (*source_index + 1) as u32;
        let page_id = *page_map
            .get(&page_number)
            .ok_or_else(|| anyhow!("Page {} does not exist.", page_number))?;
        let [left, bottom, right, top] = page_box(&document, page_id)?;
        let source_width = right - left;
        let source_height = top - bottom;
        if source_width <= 0.0 || source_height <= 0.0 {
            return Err(anyhow!("Page {} has invalid dimensions.", page_number));
        }

        let rotation = rotations
            .get(source_index)
            .copied()
            .unwrap_or(0)
            .rem_euclid(360);
        if ![0, 90, 180, 270].contains(&rotation) {
            return Err(anyhow!("Page rotation must be 0, 90, 180, or 270 degrees."));
        }
        let (rotated_width, rotated_height) = if rotation == 90 || rotation == 270 {
            (source_height, source_width)
        } else {
            (source_width, source_height)
        };

        let landscape = match layout.orientation.as_str() {
            "Landscape" => true,
            "Auto" => rotated_width > rotated_height,
            _ => false,
        };
        let (target_width, target_height) = if landscape {
            (paper_width.max(paper_height), paper_width.min(paper_height))
        } else {
            (paper_width.min(paper_height), paper_width.max(paper_height))
        };

        let fit_scale = (target_width / rotated_width).min(target_height / rotated_height);
        let scale = match layout.scale_mode.as_str() {
            "Actual Size (100%)" => 1.0,
            "Shrink to Fit" => fit_scale.min(1.0),
            "Fill Page (Crop)" => {
                (target_width / rotated_width).max(target_height / rotated_height)
            }
            "Custom %..." => (layout.custom_scale_percent / 100.0).clamp(0.01, 10.0),
            _ => fit_scale,
        };
        let placed_width = rotated_width * scale;
        let placed_height = rotated_height * scale;
        let offset_x = (target_width - placed_width) / 2.0;
        let offset_y = (target_height - placed_height) / 2.0;

        let (a, b, c, d, e, f) = match rotation {
            90 => (
                0.0,
                scale,
                -scale,
                0.0,
                offset_x + scale * top,
                offset_y - scale * left,
            ),
            180 => (
                -scale,
                0.0,
                0.0,
                -scale,
                offset_x + scale * right,
                offset_y + scale * top,
            ),
            270 => (
                0.0,
                -scale,
                scale,
                0.0,
                offset_x - scale * bottom,
                offset_y + scale * right,
            ),
            _ => (
                scale,
                0.0,
                0.0,
                scale,
                offset_x - scale * left,
                offset_y - scale * bottom,
            ),
        };

        let prefix = format!("q\n{a:.8} {b:.8} {c:.8} {d:.8} {e:.8} {f:.8} cm\n").into_bytes();
        let prefix_id = document.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), prefix));
        let suffix_id = document.add_object(lopdf::Stream::new(
            lopdf::Dictionary::new(),
            b"\nQ\n".to_vec(),
        ));
        let mut contents = vec![Object::Reference(prefix_id)];
        contents.extend(
            document
                .get_page_contents(page_id)
                .into_iter()
                .map(Object::Reference),
        );
        contents.push(Object::Reference(suffix_id));

        let page_dictionary = document.get_dictionary_mut(page_id)?;
        page_dictionary.set("Contents", Object::Array(contents));
        page_dictionary.set(
            "MediaBox",
            vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(target_width as f32),
                Object::Real(target_height as f32),
            ],
        );
        page_dictionary.set(
            "CropBox",
            vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(target_width as f32),
                Object::Real(target_height as f32),
            ],
        );
        page_dictionary.set("Rotate", Object::Integer(0));
    }

    let keep: std::collections::BTreeSet<u32> =
        selected.iter().map(|index| (*index + 1) as u32).collect();
    let remove: Vec<u32> = (1..=page_count as u32)
        .filter(|page_number| !keep.contains(page_number))
        .collect();
    if !remove.is_empty() {
        document.delete_pages(&remove);
        document.prune_objects();
    }
    document
        .save(output)
        .with_context(|| format!("Could not save print-ready PDF: {}", output.display()))?;
    Ok(())
}

pub fn render_page_preview(
    path: &Path,
    page_index: usize,
    target_width: i32,
    password: Option<&str>,
) -> Result<RgbImage> {
    let pdfium = Pdfium::default();
    let document = pdfium.load_pdf_from_file(path, password)?;
    let pdfium_page_index =
        u16::try_from(page_index).context("Page index exceeds PDFium's supported range")?;
    let page = document
        .pages()
        .get(pdfium_page_index)
        .with_context(|| format!("Page {} does not exist", page_index + 1))?;
    let image = page
        .render_with_config(&PdfRenderConfig::new().set_target_width(target_width))
        .context("Could not render page preview")?
        .as_image()
        .to_rgb8();
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_pdfium_password_errors() {
        let error = anyhow::Error::new(PdfiumError::PdfiumLibraryInternalError(
            PdfiumInternalError::PasswordError,
        ));
        assert!(is_password_error(&error));
        assert!(!is_password_error(&anyhow!("invalid PDF")));
    }
}
