//! Was je nach Betriebssystem anders geht: Dateien und Links mit dem Standardprogramm öffnen, eine Datei im
//! Dateimanager zeigen, in den Papierkorb legen, und der Name des Systems für Rückmeldungen.

use std::path::Path;
use std::process::Command;

/// Öffnet eine Datei oder einen https-Link mit dem Programm, das das System dafür vorsieht.
pub fn open(target: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    Command::new("open").arg(target).spawn()?;
    // `url.dll` öffnet Dateien und Links wie ein Doppelklick, ohne Konsolenfenster und ohne dass `cmd` das
    // Ziel deuten muss (`&` in einem Link).
    #[cfg(windows)]
    Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(target).spawn()?;
    #[cfg(not(any(target_os = "macos", windows)))]
    Command::new("xdg-open").arg(target).spawn()?;
    Ok(())
}

/// Zeigt eine Datei oder einen Ordner im Finder oder Explorer, ausgewählt.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    Command::new("open").arg("-R").arg(path).spawn()?;
    // Der Explorer liest `/select,` und den Pfad als ein Argument; Anführungszeichen nur um den Pfad.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn()?;
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()?;
    Ok(())
}

/// Das System mit Version, wie es unter einer Rückmeldung steht, etwa „macOS 15.2“ oder „Windows 10.0.26100“.
pub fn name() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("sw_vers").arg("-productVersion").output().ok()?;
        let version = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (!version.is_empty()).then(|| format!("macOS {version}"))
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // „Microsoft Windows [Version 10.0.26100.2605]“; ohne Konsolenfenster
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = Command::new("cmd").args(["/c", "ver"]).creation_flags(CREATE_NO_WINDOW).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let version = text.split("Version").nth(1)?.trim().trim_end_matches(']').trim().to_string();
        (!version.is_empty()).then(|| format!("Windows {version}"))
    }
    // „Linux Ubuntu 24.04.1 LTS“ aus /etc/os-release
    #[cfg(target_os = "linux")]
    {
        let release = std::fs::read_to_string("/etc/os-release").ok()?;
        let pretty = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="))?.trim_matches('"').trim();
        (!pretty.is_empty()).then(|| format!("Linux {pretty}"))
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    None
}

/// Legt eine Datei oder einen Ordner in den Papierkorb von Windows oder Linux (freedesktop.org); von dort lässt
/// sie sich an ihren Ort zurücklegen. (Auf dem Mac verschiebt `commands::review_delete` selbst nach `~/.Trash`.)
#[cfg(any(windows, target_os = "linux"))]
pub fn to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}
