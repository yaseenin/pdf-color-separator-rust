# Building on Windows

## Requirements

- Windows 10 or later, 64-bit
- Rust stable toolchain
- A compatible 64-bit PDFium runtime DLL

## PDFium runtime

The Rust binding does not bundle PDFium. It first looks for the platform PDFium library in the application's working directory, then tries the system library search path. On Windows, place a compatible 64-bit pdfium.dll beside the executable.

Use a trusted PDFium binary distribution and keep the DLL version compatible with the pdfium-render crate pinned in Cargo.toml. Upstream documentation:

- https://docs.rs/pdfium-render/0.8.26/pdfium_render/
- https://github.com/bblanchon/pdfium-binaries/releases

Do not distribute a DLL from an unverified download site.

## Development build

Run these commands from the directory containing `Cargo.toml`:

    cargo check
    cargo test
    cargo run

## Release build

    cargo build --release

The executable is written to target\release\pdf-color-splitter.exe.

## Current implementation and remaining work

The Rust app includes multi-document tabs, analysis and preview, page selection/reclassification/rotation/deletion/undo, PDF exports and merging, password prompts, pricing and binding editors, settings, and print workflows. See [MIGRATION_PLAN.md](MIGRATION_PLAN.md) for implemented scope and remaining checks.

The project has not yet been verified against a representative set of real PDFs and Windows printers. In particular, Windows printing delegates through the registered viewer's `printto` verb, which cannot reliably enforce per-job duplex, collation, grayscale, or DPI settings. Installer, app icon, PDF association, and upgrade/uninstall behavior are also not implemented.
