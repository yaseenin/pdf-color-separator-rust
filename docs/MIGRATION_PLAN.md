# PDF Color Splitter v4 to Rust migration checklist

This checklist is based on the original pdf_color_splitter.py (3,622 lines), README, build script, PyInstaller spec, and Inno Setup scripts. It is intentionally explicit so features are not silently dropped.

## Milestone 1 — PDF core and first desktop workspace

- [x] Rust desktop application shell (eframe/egui)
- [x] PDFium-based PDF opening and page rendering
- [x] Original color detection algorithm and defaults
- [x] Original Loose / Normal / Strict / Chart thresholds (settings model; UI presets pending)
- [x] Color and ink percentages
- [x] Separate Color and B/W page lists
- [x] Manual reclassification of selected pages
- [x] Save Color, Save B/W, Save Both using original PDF pages (not rasterized)
- [ ] Build and runtime verification on Windows with PDFium DLL

## Milestone 2 — workspace parity

- [ ] Multiple document tabs, close-tab confirmation, CLI/Explorer open-with
- [ ] Global and workspace drag-and-drop
- [ ] Page thumbnail cards, zoom levels XS/S/M/L/XL and grid/list view
- [ ] Full page preview with zoom and previous/next navigation
- [ ] Multi-select, Ctrl/Shift selection, range parser, select all/deselect all
- [ ] Drag pages between Color and B/W panels
- [ ] Move selected/all pages to Color or B/W
- [ ] Delete selected pages
- [ ] Rotate selected pages and reset rotation
- [ ] Jump to page, sort, swap panels
- [ ] Undo history and cancelable background analysis
- [ ] Recent files (last 8) and persisted settings

## Milestone 3 — print and pricing parity

- [ ] Print Both / Color / B/W
- [ ] Printer discovery and printer selection (Windows and non-Windows)
- [ ] Copies, collate, duplex, grayscale B/W, cleanup delay
- [ ] Paper sizes, custom paper dimensions, orientation
- [ ] Actual Size, Fit to Page, Shrink to Fit, Fill/Crop, Custom %
- [ ] Print DPI and temporary PDF generation
- [ ] Price modes: Regular, Specialty, Photo, add/edit/delete custom modes
- [ ] Color page pricing and B/W first-10/after-10 tiers
- [ ] Binding type and page-range pricing
- [ ] Binding Settings editor
- [ ] Detailed bill breakdown and live total
- [ ] Save/restore settings and config migration

## Milestone 4 — app integrations and release

- [ ] Open Color/BW/Both in Acrobat
- [ ] Keyboard shortcuts (Ctrl+O, Ctrl+S, Ctrl+P, Delete, M, Ctrl+Z, F1)
- [ ] Help dialog and tooltips
- [ ] Status bar, page counts, progress and error handling
- [ ] Empty-state UI
- [ ] Professional Windows installer, Start Menu/Desktop shortcuts
- [ ] PDF file association and context-menu integration
- [ ] Settings-preserving uninstall and upgrade handling
- [ ] App icon and version metadata
- [ ] Regression tests against Python v4 behavior

## Compatibility decisions to validate

- [ ] Compare PDFium rendering against PyMuPDF for color-classification edge cases
- [ ] Compare exported page order and content against PyMuPDF output
- [ ] Test encrypted PDFs and password prompts
- [ ] Test malformed PDFs, very large PDFs, transparency, annotations and unusual page sizes
- [ ] Verify all printer-specific behavior on Windows 10/11
- [ ] Verify no output is silently rasterized or loses vector content

A checked item means implementation work exists in the repository; it does not mean the entire application has been released. Windows build and real PDF regression tests must pass before marking the migration complete.
