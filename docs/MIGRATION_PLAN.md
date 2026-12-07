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
- [x] PDF file drag-and-drop; [ ] drag pages between panels
- [x] Basic page thumbnails; [ ] zoom levels XS/S/M/L/XL and grid/list view
- [x] Full page preview with zoom and previous/next navigation
- [x] Multi-select, Ctrl/Shift selection, range parser, select all/deselect all
- [ ] Drag pages between Color and B/W panels
- [x] Move selected pages to Color or B/W; [ ] move all pages
- [x] Delete selected pages
- [x] Rotate selected pages and reset rotation
- [ ] Jump to page, sort, swap panels
- [x] Undo history for page operations; [ ] cancelable background analysis
- [x] Recent files (last 8) and persisted settings, including migration from the Python v4 JSON layout

## Milestone 3 — print and pricing parity

- [ ] Print Both / Color / B/W
- [ ] Printer discovery and printer selection (Windows and non-Windows)
- [ ] Copies, collate, duplex, grayscale B/W, cleanup delay
- [ ] Paper sizes, custom paper dimensions, orientation
- [ ] Actual Size, Fit to Page, Shrink to Fit, Fill/Crop, Custom %
- [ ] Print DPI and temporary PDF generation
- [x] Regular, Specialty, Photo pricing modes and selector; [ ] add/edit/delete custom modes
- [x] Color page pricing and B/W first-10/after-10 tiers
- [x] Binding type and page-range calculation; [ ] editable binding price UI
- [ ] Binding Settings editor
- [ ] Detailed bill breakdown and live total
- [ ] Save/restore settings and config migration

## Milestone 4 — app integrations and release

- [ ] Open Color/BW/Both in Acrobat
- [x] Ctrl+O, Ctrl+S, Delete, M, Ctrl+Z, Ctrl+R, Escape, Space, A; [ ] Ctrl+P, Ctrl+W, F1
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
