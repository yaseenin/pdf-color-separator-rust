# PDF Color Splitter v4 Rust migration checklist

The Python application remains the behavior reference. A checked implementation item means Rust code exists; it does not mean the feature has passed real-PDF or platform regression testing.

## Milestone 1 — PDF core

- [x] eframe/egui desktop shell
- [x] PDFium opening, rendering, page analysis, and password prompt
- [x] Original color-detection thresholds, sample step, presets, and ink calculation
- [x] Color/B/W classification and manual reclassification
- [x] Save Color, Save B/W, Save Both, and merged PDF using original page objects
- [ ] Windows runtime verification with the bundled/installed PDFium DLL

## Milestone 2 — workspace parity

- [x] Multiple document tabs and close confirmation
- [x] Open a PDF from the file dialog, command-line argument, recent list, and OS file drag-and-drop
- [ ] Windows Explorer file association and context-menu integration
- [x] Page thumbnails, XS/S/M/L/XL zoom, and grid/list view
- [x] Acrobat-inspired dark/light toolbars, color-accented page panels, scrollable tools, page-range copy, and per-panel price summaries
- [x] Full-page preview with zoom and previous/next navigation
- [x] Ctrl/Shift multi-select, page-range parser, select/deselect all, and jump-to-page
- [x] Drag pages between Color/B/W panels
- [x] Move selected pages and all pages between panels; sort and swap groups
- [x] Delete confirmation and undo for page classification, deletion, and rotation
- [x] Rotate selected pages and reset rotation
- [x] Cancelable background analysis, including separate progress/cancellation by tab
- [x] Recent files (last 8), persisted settings, and Python v4 JSON migration

## Milestone 3 — printing and pricing

- [x] Print Both / Color / B/W workflows
- [x] Printer discovery and selection
- [x] Paper sizes, custom dimensions, orientation, and all scaling modes
- [x] Copies, duplex, collate, grayscale option, DPI selection, temporary print PDFs, and cleanup delay
- [x] Built-in and custom price modes with add/edit/rename/delete
- [x] Color page price and B/W first-10/after-10 tiers
- [x] Binding page bands and editable binding prices/types
- [x] Live estimate and detailed bill breakdown
- [x] Settings dialog and persisted print/performance/default/pricing settings
- [ ] Verify printer-specific settings on Windows 10/11. Windows `printto` delegates the job to the registered PDF viewer and cannot reliably enforce per-job duplex, collation, grayscale, or DPI settings.

## Milestone 4 — integration and release

- [x] Export Color/B/W/Both to the system's default PDF viewer (not Acrobat-specific)
- [x] Ctrl+O, Ctrl+S, Ctrl+Shift+S, Ctrl+P, Ctrl+W, F1, Delete, M, Ctrl+Z, Ctrl+R, Escape, Space, and A
- [x] Help dialog, page context menu, status, counts, progress, and explicit error reporting
- [x] Empty state and close/exit confirmations
- [ ] Installer, Start Menu/Desktop shortcuts, app icon, version metadata, and PDF file association
- [ ] Settings-preserving upgrade and uninstall behavior
- [ ] Compare full Python v4 workflows against the Rust app on representative PDFs and printers

## Compatibility testing still required

- [ ] Compare PDFium detection with PyMuPDF on color-classification edge cases
- [ ] Compare extracted page order/content and rotation against PyMuPDF output
- [ ] Test encrypted PDFs, including incorrect passwords and extraction/printing after decryption
- [ ] Test malformed/large PDFs, transparency, annotations, and unusual page sizes
- [ ] Verify print output and driver options on Windows 10/11 and supported CUPS systems
- [ ] Verify no exported document loses vector content or silently rasterizes
