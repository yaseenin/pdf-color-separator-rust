# PDF Color Splitter — Rust migration

This repository contains the Rust desktop rewrite. The workspace copy of `pdf_color_splitter.py` remains the behavioral reference.

## Status

The Rust app now covers the main PDF workspace, analysis, editing, pricing, settings, and print workflows. It is not yet a release-verified replacement: Windows printer-driver behavior, packaging/file association, and full regression testing remain.

## Features

- Open PDFs from the file dialog, command line, recent files, and OS drag-and-drop; keep multiple documents in tabs.
- Analyze Color/B&W pages using the original saturation, pixel-ratio, sample-step, and ink-coverage rules. Supports sensitivity presets, cancellation, and password-protected PDFs.
- Select by click/Ctrl/Shift, page ranges, select all, and jump to a page. Reclassify by drag/drop or controls; rotate, delete with confirmation, undo, sort, swap, and preview.
- Save Color, B/W, both groups, or a merged PDF from original page objects; user rotations are retained without rasterizing saved pages.
- Configure and submit Color/B/W print jobs, paper sizes, custom dimensions, orientation, scaling, copies, duplex, collate, and printer selection.
- Manage price modes and binding prices, view page-range-based estimates and bill breakdowns, and configure persisted app defaults.
- Open exported page groups in the system PDF viewer and use the built-in shortcuts/help.

## Technology and runtime

- Desktop UI: eframe/egui
- PDF rendering and analysis: PDFium through `pdfium-render`
- Page extraction and print-layout PDFs: `lopdf`
- Image processing: `image`
- Native file dialogs: `rfd`

PDFium is a runtime dependency. The app searches beside the executable and then in system library paths. On Windows, place a compatible 64-bit `pdfium.dll` beside the executable. See [docs/BUILDING.md](docs/BUILDING.md).

## Build and test

Install a current stable Rust toolchain, then run:

```powershell
cargo check
cargo test
cargo run
```

The tests cover detection, pricing/config migration, page-range handling, tab state, and password-error classification. Real-PDF regression testing and Windows printer testing are still required.

## Compatibility notes

- Saved Color/B/W/merged PDFs retain source page objects and vector content. Print-layout exports also preserve vector content unless printer/viewer behavior changes it.
- Rendering and extraction use separate libraries. Unsupported or malformed input reports an error; the app does not silently replace normal exports with raster output.
- Windows uses the registered PDF viewer's `printto` verb. That interface does not reliably accept per-job duplex, collation, grayscale, or DPI settings; those values are sent through CUPS on supported non-Windows systems. Verify printer-specific behavior before release.
- Opening exported groups launches the system's default PDF viewer; it does not require or guarantee Adobe Acrobat.
- Installer, app icon, PDF association/context-menu integration, and settings-preserving upgrade/uninstall behavior are not included yet.

See [docs/MIGRATION_PLAN.md](docs/MIGRATION_PLAN.md) for the remaining compatibility and release checklist.
