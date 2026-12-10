//! Start Blether at login (spec ergonomics-and-history G25): an XDG autostart entry,
//! `$XDG_CONFIG_HOME/autostart/blether.desktop`, which every XDG desktop (KDE Plasma, GNOME,
//! …) starts at login. The file is the setting: it is not kept in `Prefs`, so turning it off
//! in the desktop's own autostart settings shows here, and an exported settings file never
//! carries it to another computer. "Start in the tray" is `--tray` in its `Exec`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::updates::Kind;

/// The argument that starts Blether hidden, in the tray.
pub const TRAY_ARG: &str = "--tray";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Autostart {
    pub enabled: bool,
    /// Start hidden in the tray. Without an entry: what turning it on would choose (yes).
    pub tray: bool,
}

pub fn path() -> PathBuf {
    weechat_local::config_home().join("autostart").join("blether.desktop")
}

/// What to start at login: the AppImage itself (never the program inside its temporary
/// mount), the install script's program, `blether` from a package (on PATH, as its menu
/// entry does), or else this program.
pub fn program() -> PathBuf {
    match Kind::detect() {
        Kind::AppImage(path) => path,
        Kind::Script { binary, .. } => binary,
        Kind::Package => PathBuf::from("blether"),
        Kind::Dev => {
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("blether"));
            // After the file was replaced, Linux appends " (deleted)".
            match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
                Some(s) => PathBuf::from(s),
                None => exe,
            }
        }
    }
}

pub fn status() -> Autostart {
    status_at(&path())
}

pub fn set(enabled: bool, tray: bool) -> std::io::Result<Autostart> {
    set_at(&path(), &program(), enabled, tray)
}

/// At start: an entry that is on but starts another program (the AppImage was moved, or
/// Blether is now installed another way) is written again for this one.
pub fn refresh() -> std::io::Result<()> {
    refresh_at(&path(), &program())
}

pub fn status_at(path: &Path) -> Autostart {
    let Ok(text) = std::fs::read_to_string(path) else { return Autostart { enabled: false, tray: true } };
    let value = |key: &str| entry_value(&text, key);
    let off = value("Hidden").is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || value("X-GNOME-Autostart-enabled").is_some_and(|v| v.eq_ignore_ascii_case("false"));
    let tray = value("Exec").is_some_and(|exec| exec.split_whitespace().any(|a| a == TRAY_ARG));
    Autostart { enabled: !off, tray }
}

pub fn set_at(path: &Path, program: &Path, enabled: bool, tray: bool) -> std::io::Result<Autostart> {
    if enabled {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("desktop.tmp");
        std::fs::write(&tmp, entry(program, tray))?;
        std::fs::rename(&tmp, path)?;
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(status_at(path))
}

pub fn refresh_at(path: &Path, program: &Path) -> std::io::Result<()> {
    let now = status_at(path);
    if !now.enabled {
        return Ok(());
    }
    let text = std::fs::read_to_string(path)?;
    if entry_value(&text, "Exec") != Some(exec_line(program, now.tray).as_str()) {
        tracing::info!("autostart entry updated to start {}", program.display());
        set_at(path, program, true, now.tray)?;
    }
    Ok(())
}

/// The value of `key` in the `[Desktop Entry]` group.
fn entry_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim());
        }
    }
    None
}

pub fn entry(program: &Path, tray: bool) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Blether\n\
         Comment=Started at login by Blether's setting (Settings → Connection)\n\
         Exec={}\n\
         Icon=blether\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n\
         X-KDE-autostart-phase=2\n",
        exec_line(program, tray)
    )
}

fn exec_line(program: &Path, tray: bool) -> String {
    let mut line = exec_arg(&program.to_string_lossy());
    if tray {
        line.push(' ');
        line.push_str(TRAY_ARG);
    }
    line
}

/// One `Exec` argument, as the Desktop Entry specification wants it: quoted when it holds a
/// reserved character (inside quotes `"`, `` ` ``, `$` and `\` take a backslash), `%`
/// doubled, then the value's own escaping (`\` → `\\`).
fn exec_arg(arg: &str) -> String {
    const RESERVED: &[char] = &[' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`'];
    let arg = arg.replace('%', "%%");
    let field = if arg.contains(RESERVED) {
        let mut quoted = String::from("\"");
        for c in arg.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
        quoted
    } else {
        arg
    };
    field.replace('\\', "\\\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_off_and_tray() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("autostart/blether.desktop");
        assert_eq!(status_at(&path), Autostart { enabled: false, tray: true });

        let program = Path::new("/home/me/Apps/blether.AppImage");
        assert_eq!(set_at(&path, program, true, true).unwrap(), Autostart { enabled: true, tray: true });
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\nExec=/home/me/Apps/blether.AppImage --tray\n"), "{text}");

        assert_eq!(set_at(&path, program, true, false).unwrap(), Autostart { enabled: true, tray: false });
        assert!(std::fs::read_to_string(&path).unwrap().contains("\nExec=/home/me/Apps/blether.AppImage\n"));

        assert_eq!(set_at(&path, program, false, false).unwrap(), Autostart { enabled: false, tray: true });
        assert!(!path.exists());
        // Turning off what is already off is fine.
        set_at(&path, program, false, true).unwrap();
    }

    #[test]
    fn quoting() {
        assert_eq!(exec_line(Path::new("/opt/My Apps/blether"), true), "\"/opt/My Apps/blether\" --tray");
        assert_eq!(exec_line(Path::new("/a/100%/b$c"), false), "\"/a/100%%/b\\\\$c\"");
        assert_eq!(exec_line(Path::new("blether"), false), "blether");
    }

    #[test]
    fn turned_off_by_the_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether.desktop");
        std::fs::write(&path, format!("{}Hidden=true\n", entry(Path::new("/x/blether"), true))).unwrap();
        assert_eq!(status_at(&path), Autostart { enabled: false, tray: true });
        std::fs::write(&path, entry(Path::new("/x/blether"), false).replace("enabled=true", "enabled=false")).unwrap();
        assert!(!status_at(&path).enabled);
        // A key in another group does not count.
        std::fs::write(&path, format!("{}[Desktop Action x]\nHidden=true\n", entry(Path::new("/x/blether"), false))).unwrap();
        assert!(status_at(&path).enabled);
    }

    #[test]
    fn refresh_follows_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether.desktop");
        // Off: nothing written.
        refresh_at(&path, Path::new("/new/blether")).unwrap();
        assert!(!path.exists());

        set_at(&path, Path::new("/old/blether.AppImage"), true, true).unwrap();
        refresh_at(&path, Path::new("/new/blether")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\nExec=/new/blether --tray\n"), "{text}");
        assert_eq!(status_at(&path), Autostart { enabled: true, tray: true });
    }
}
