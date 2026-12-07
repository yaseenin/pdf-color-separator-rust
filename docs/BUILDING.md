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

    cargo check
    cargo test
    cargo run

## Release build

    cargo build --release

The executable is written to target\release\pdf-color-splitter.exe.

The first milestone opens, analyzes, previews, reclassifies, and exports selected pages. The print dialog, pricing/binding dialogs, multi-tab workspace, undo stack, rotation workflow, drag-and-drop, Acrobat handoff, and professional installer still need their own parity work. See MIGRATION_PLAN.md.
