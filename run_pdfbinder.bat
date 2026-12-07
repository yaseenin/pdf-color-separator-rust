@echo off
REM Build the project in release mode
cargo build --release

REM Run the executable
.\target\release\pdf-print-seperator.exe