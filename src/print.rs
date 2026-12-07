use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct PrintQueueOptions {
    pub paper_size: String,
    pub duplex_mode: String,
    pub collate: bool,
    pub grayscale: bool,
    pub dpi: u32,
}

pub fn list_printers() -> Vec<String> {
    #[cfg(windows)]
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            "Get-Printer | Select-Object -ExpandProperty Name",
        ])
        .output();

    #[cfg(not(windows))]
    let output = Command::new("lpstat").args(["-p"]).output();

    if let Ok(output) = output {
        let text = String::from_utf8_lossy(&output.stdout);
        let printers: Vec<String> = text
            .lines()
            .filter_map(|line| {
                #[cfg(windows)]
                {
                    let value = line.trim();
                    (!value.is_empty()).then(|| value.to_string())
                }
                #[cfg(not(windows))]
                {
                    line.strip_prefix("printer ")
                        .and_then(|v| v.split_whitespace().next())
                        .map(str::to_string)
                }
            })
            .collect();
        if !printers.is_empty() {
            return printers;
        }
    }
    vec!["Default Printer".into()]
}

pub fn send_to_printer(
    path: &Path,
    printer: &str,
    copies: u32,
    options: &PrintQueueOptions,
) -> Result<()> {
    if !path.is_file() {
        return Err(anyhow!("Print PDF does not exist: {}", path.display()));
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows_sys::Win32::UI::Shell::ShellExecuteW;

        fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
            value.encode_wide().chain(std::iter::once(0)).collect()
        }
        fn wide_text(value: &str) -> Vec<u16> {
            value.encode_utf16().chain(std::iter::once(0)).collect()
        }

        // ShellExecute's printto verb delegates job options to the registered PDF
        // viewer and cannot reliably override its printer DEVMODE settings.
        let _driver_managed_options = options;
        let operation = wide_text("printto");
        let file = wide(path.as_os_str());
        let printer_argument = if printer.contains(' ') {
            format!("\"{printer}\"")
        } else {
            printer.to_string()
        };
        let parameters = wide_text(&printer_argument);
        let directory = wide(path.parent().unwrap_or_else(|| Path::new(".")).as_os_str());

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
                    if com_result >= 0 {
                        CoUninitialize();
                    }
                    return Err(anyhow!(
                        "Windows print submission failed (ShellExecute code {}).",
                        result as isize
                    ));
                }
            }
            if com_result >= 0 {
                CoUninitialize();
            }
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let sides = match options.duplex_mode.as_str() {
            "Long-edge flip" => "two-sided-long-edge",
            "Short-edge flip" => "two-sided-short-edge",
            _ => "one-sided",
        };
        let media = match options.paper_size.as_str() {
            "Letter (8.5×11\")" => Some("Letter"),
            "Legal (8.5×14\")" => Some("Legal"),
            "Tabloid (11×17\")" => Some("Tabloid"),
            "A3 (297×420mm)" => Some("A3"),
            "A4 (210×297mm)" => Some("A4"),
            "A5 (148×210mm)" => Some("A5"),
            "A6 (105×148mm)" => Some("A6"),
            "B4 (257×364mm)" => Some("B4"),
            "B5 (176×250mm)" => Some("B5"),
            "Executive (7.25×10.5\")" => Some("Executive"),
            "Statement (5.5×8.5\")" => Some("Statement"),
            _ => None,
        };

        let mut command = Command::new("lpr");
        command
            .arg("-P")
            .arg(printer)
            .arg("-#")
            .arg(copies.max(1).to_string())
            .arg("-o")
            .arg(format!("sides={sides}"))
            .arg("-o")
            .arg(format!(
                "Collate={}",
                if options.collate { "True" } else { "False" }
            ))
            .arg("-o")
            .arg(format!("printer-resolution={}dpi", options.dpi.max(72)));
        if let Some(media) = media {
            command.arg("-o").arg(format!("media={media}"));
        }
        if options.grayscale {
            command.arg("-o").arg("print-color-mode=monochrome");
        }
        let status = command.arg(path).status().context("Could not start lpr")?;
        if !status.success() {
            return Err(anyhow!("lpr returned exit status {status}"));
        }
        Ok(())
    }
}

/// Opens the Windows driver's native Printing Preferences dialog for a printer.
/// The driver persists these defaults; the PDF viewer may still override them per job.
#[cfg(windows)]
pub fn open_printer_preferences(printer: &str) -> Result<()> {
    if printer.trim().is_empty() || printer == "Default Printer" {
        return Err(anyhow!(
            "Select an installed printer before opening its preferences."
        ));
    }
    let status = Command::new("rundll32.exe")
        .args(["printui.dll,PrintUIEntry", "/e", "/n", printer])
        .spawn()
        .context("Could not open Windows printer preferences")?;
    drop(status);
    Ok(())
}

/// Native printer preferences are available only through the Windows print driver.
#[cfg(not(windows))]
pub fn open_printer_preferences(_printer: &str) -> Result<()> {
    Err(anyhow!(
        "Native printer preferences are available only on Windows."
    ))
}
