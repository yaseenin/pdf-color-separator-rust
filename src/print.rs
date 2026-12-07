use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::Command;

pub fn list_printers() -> Vec<String> {
    #[cfg(windows)]
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", "Get-Printer | Select-Object -ExpandProperty Name"])
        .output();

    #[cfg(not(windows))]
    let output = Command::new("lpstat").args(["-p"]).output();

    if let Ok(output) = output {
        let text = String::from_utf8_lossy(&output.stdout);
        let printers: Vec<String> = text.lines()
            .filter_map(|line| {
                #[cfg(windows)]
                { let value = line.trim(); (!value.is_empty()).then(|| value.to_string()) }
                #[cfg(not(windows))]
                { line.strip_prefix("printer ").and_then(|v| v.split_whitespace().next()).map(str::to_string) }
            })
            .collect();
        if !printers.is_empty() {
            return printers;
        }
    }
    vec!["Default Printer".into()]
}

pub fn send_to_printer(path: &Path, printer: &str, copies: u32) -> Result<()> {
    if !path.is_file() {
        return Err(anyhow!("Print PDF does not exist: {}", path.display()));
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        use windows_sys::Win32::UI::Shell::ShellExecuteW;

        fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
            value.encode_wide().chain(std::iter::once(0)).collect()
        }
        fn wide_text(value: &str) -> Vec<u16> {
            value.encode_utf16().chain(std::iter::once(0)).collect()
        }

        let operation = wide_text("printto");
        let file = wide(path.as_os_str());
        let printer_argument = if printer.contains(' ') {
            format!("\"{printer}\"")
        } else {
            printer.to_string()
        };
        let parameters = wide_text(&printer_argument);
        let directory = wide(path.parent().unwrap_or_else(|| Path::new("." )).as_os_str());

        unsafe {
            let com_result = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            for _ in 0..copies.max(1) {
                let result = ShellExecuteW(
                    std::ptr::null_mut(),
                    operation.as_ptr(),
                    file.as_ptr(),
                    parameters.as_ptr(),
                    directory.as_ptr(),
                    0,
                );
                if result as isize <= 32 {
                    if com_result >= 0 { CoUninitialize(); }
                    return Err(anyhow!("Windows print submission failed (ShellExecute code {}).", result as isize));
                }
            }
            if com_result >= 0 { CoUninitialize(); }
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let status = Command::new("lpr")
            .arg("-P")
            .arg(printer)
            .arg("-#")
            .arg(copies.max(1).to_string())
            .arg(path)
            .status()
            .context("Could not start lpr")?;
        if !status.success() {
            return Err(anyhow!("lpr returned exit status {status}"));
        }
        Ok(())
    }
}
