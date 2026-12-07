# PDF Color Splitter — Rust migration

This repository is the Rust rewrite of [yaseenin/pdf-print-seperator](https://github.com/yaseenin/pdf-print-seperator).

## Migration status

This is an incremental, feature-preserving migration. The original Python application remains the behavioral reference. The first implementation milestone ports the color-detection rules, PDF page rendering, page classification, page extraction, and the initial desktop workspace.

**This is not yet a complete v4 replacement.** The remaining feature checklist is tracked in [docs/MIGRATION_PLAN.md](docs/MIGRATION_PLAN.md). Do not replace the Python application with this build until the checklist is complete and regression-tested.

## Technology

- Rust desktop UI: eframe/egui
- PDF rendering: PDFium through `pdfium-render`
- PDF page extraction: `lopdf`
- Image processing: `image`
- Native file dialogs: `rfd`

PDFium is a runtime dependency. The application looks for the platform PDFium library beside the executable, then in the system library paths. For Windows, place the 64-bit `pdfium.dll` beside the executable. See [docs/BUILDING.md](docs/BUILDING.md).

## Build

Install Rust stable (Rust 1.80 or later), then:

```powershell
cargo check
cargo run
```

The app requires a compatible PDFium runtime to open and render PDF files.

## Important compatibility notes

- The color detector is ported from the original source: saturation/chroma threshold, pixel ratio threshold, sample step, and the ink-coverage calculation are preserved.
- PDF output is page extraction from the original PDF object model; pages are not rasterized when saving Color/B&W PDFs.
- Rendering and extraction use separate libraries. A PDF that one library can open but the other cannot will report an explicit error rather than silently rasterizing or altering it.
- Printing, pricing dialogs, binding, multi-tab management, keyboard shortcuts, undo, rotation, drag-and-drop, Acrobat handoff, and the full settings UI are tracked for subsequent migration milestones.

## Source of truth

The original Python source and installer files are kept unchanged in the original repository. This repository contains the Rust implementation only.
