//! "Start at login": the entry the tray menu writes so the desktop app comes
//! back after a restart, and removes again when the item is turned off. On
//! Linux a freedesktop autostart desktop entry; on macOS a LaunchAgent that
//! runs at load and is *not* kept alive, so Quit still quits. Windows has
//! neither, and hides the menu item there.

use std::io;
use std::path::{Path, PathBuf};

/// The directory the entry lives in, or `None` where the tray hides the item.
pub fn dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home().join(".config"));
        Some(base.join("autostart"))
    }
    #[cfg(target_os = "macos")]
    {
        Some(home().join("Library").join("LaunchAgents"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The path the entry should run, stable across upgrades. Under Homebrew on
/// Linux `current_exe` resolves to a versioned `Cellar` path that the next
/// upgrade deletes, so it is rewritten to the `opt` path the formula's own
/// menu entry uses.
pub fn stable_exe(exe: &Path) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        let s = exe.to_string_lossy();
        if let Some(at) = s.find("/Cellar/") {
            return PathBuf::from(format!(
                "{}/opt/llmman-desktop/bin/llmman-desktop",
                &s[..at]
            ));
        }
    }
    exe.to_path_buf()
}

/// The file name inside the directory, per platform.
pub fn entry_name(macos: bool) -> &'static str {
    if macos {
        "org.llmman.desktop.plist"
    } else {
        "llmman-desktop.desktop"
    }
}

/// A freedesktop autostart entry. A path containing a space is quoted, as the
/// desktop entry spec requires, so the entry survives a path with a space.
pub fn desktop_entry(exe: &Path) -> String {
    let exe = exe.to_string_lossy();
    let exec = if exe.contains(' ') {
        format!("\"{}\"", exe.replace('"', "\\\""))
    } else {
        exe.into_owned()
    };
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=llmman\n\
         Comment=Tray icon for llmman: opens the web UI and keeps llmman serve running\n\
         Exec={exec}\n\
         Terminal=false\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// A LaunchAgent that runs at load. Deliberately no `KeepAlive`: quitting the
/// app must stay quit.
pub fn launch_agent(exe: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \x20 <key>Label</key>\n\
         \x20 <string>org.llmman.desktop</string>\n\
         \x20 <key>ProgramArguments</key>\n\
         \x20 <array>\n\
         \x20 \x20 <string>{}</string>\n\
         \x20 </array>\n\
         \x20 <key>RunAtLoad</key>\n\
         \x20 <true/>\n\
         </dict>\n\
         </plist>\n",
        exe.display()
    )
}

/// Writes or removes the entry in `dir`. Turning it off that was never on is
/// not an error.
pub fn write_to(dir: &Path, exe: &Path, macos: bool) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join(entry_name(macos)),
        if macos {
            launch_agent(exe)
        } else {
            desktop_entry(exe)
        },
    )
}

pub fn remove_from(dir: &Path, macos: bool) -> io::Result<()> {
    match std::fs::remove_file(dir.join(entry_name(macos))) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Whether the entry exists, i.e. whether the item should show checked.
pub fn enabled() -> bool {
    dir()
        .map(|d| d.join(entry_name(cfg!(target_os = "macos"))).exists())
        .unwrap_or(false)
}

/// Turns the entry on or off for the running program.
pub fn set(on: bool) -> io::Result<()> {
    let Some(dir) = dir() else { return Ok(()) };
    let exe = stable_exe(&std::env::current_exe()?);
    let macos = cfg!(target_os = "macos");
    if on {
        write_to(&dir, &exe, macos)
    } else {
        remove_from(&dir, macos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_names_the_program_and_quotes_a_path_with_a_space() {
        let text = desktop_entry(Path::new("/opt/my brew/llmman-desktop"));
        assert!(text.starts_with("[Desktop Entry]\n"), "{text}");
        assert!(
            text.contains("Exec=\"/opt/my brew/llmman-desktop\"\n"),
            "{text}"
        );
        assert!(text.contains("Type=Application\n"), "{text}");
        assert!(text.contains("X-GNOME-Autostart-enabled=true\n"), "{text}");
        let plain = desktop_entry(Path::new("/usr/bin/llmman-desktop"));
        assert!(plain.contains("Exec=/usr/bin/llmman-desktop\n"), "{plain}");
    }

    #[test]
    fn launch_agent_runs_at_load_and_is_not_kept_alive() {
        let text = launch_agent(Path::new("/Applications/llmman/llmman-desktop"));
        assert!(text.contains("<key>RunAtLoad</key>"), "{text}");
        assert!(text.contains("<true/>"), "{text}");
        assert!(!text.contains("KeepAlive"), "{text}");
        assert!(
            text.contains("<string>/Applications/llmman/llmman-desktop</string>"),
            "{text}"
        );
    }

    #[test]
    fn a_cellar_path_becomes_the_opt_path() {
        let exe =
            Path::new("/home/linuxbrew/.linuxbrew/Cellar/llmman-desktop/0.1.0/bin/llmman-desktop");
        assert_eq!(
            stable_exe(exe),
            PathBuf::from("/home/linuxbrew/.linuxbrew/opt/llmman-desktop/bin/llmman-desktop")
        );
        let plain = Path::new("/usr/bin/llmman-desktop");
        assert_eq!(stable_exe(plain), plain);
    }

    #[test]
    fn on_writes_and_off_removes_in_a_temporary_directory() {
        let dir = std::env::temp_dir().join(format!("llmman-autostart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let exe = Path::new("/opt/my brew/llmman-desktop");
        write_to(&dir, exe, false).expect("write on");
        assert!(dir.join("llmman-desktop.desktop").is_file());
        write_to(&dir, exe, true).expect("write macos");
        assert!(dir.join("org.llmman.desktop.plist").is_file());
        remove_from(&dir, false).expect("remove");
        remove_from(&dir, true).expect("remove");
        assert!(!dir.join("llmman-desktop.desktop").exists());
        assert!(!dir.join("org.llmman.desktop.plist").exists());
        // Turning it off again is not an error.
        remove_from(&dir, false).expect("remove twice");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
