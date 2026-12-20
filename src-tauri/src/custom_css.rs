//! User fonts and the user's style sheet (`$XDG_CONFIG_HOME/blether/custom.css`).
//!
//! The style sheet is read only while the "Use custom CSS" preference is on: a watcher sends
//! its contents to the UI on every change. `BLETHER_NO_CUSTOM_CSS=1` or `--no-custom-css`
//! ignore it, for when it hides the settings.

use std::path::{Path, PathBuf};
#[cfg(desktop)]
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher as _};

/// Largest style sheet sent to the UI.
pub const MAX_BYTES: u64 = 256 * 1024;

pub fn path() -> PathBuf {
    crate::settings::dir().join("custom.css")
}

/// Whether custom CSS is turned off for this run (environment or command line).
pub fn disabled_by_env() -> bool {
    disabled_by(std::env::var_os("BLETHER_NO_CUSTOM_CSS").as_deref(), std::env::args())
}

fn disabled_by(var: Option<&std::ffi::OsStr>, mut args: impl Iterator<Item = String>) -> bool {
    var.is_some_and(|v| !v.is_empty() && v != "0") || args.any(|a| a == "--no-custom-css")
}

/// The style sheet, if it exists and is not too big.
pub fn read(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_BYTES {
        tracing::warn!("{} is larger than {} KB: ignored", path.display(), MAX_BYTES / 1024);
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// What a new `custom.css` starts with.
pub const TEMPLATE: &str = r#"/* Blether custom CSS
 *
 * Loaded after the built-in styles while Settings → Appearance → "Use custom CSS" is on, and
 * reloaded whenever this file is saved. If it ever hides the settings, start Blether with
 * BLETHER_NO_CUSTOM_CSS=1 (or `blether --no-custom-css`) to ignore it.
 *
 * Remote images and fonts (url(https://…)) are blocked by the app's content security policy,
 * so a style sheet cannot track you; use fonts installed on this computer.
 *
 * Theme variables (set on :root; the dark theme also on :root[data-theme='dark'], the light
 * one on :root[data-theme='light'], each other theme on :root[data-theme='<name>'] with
 * <name> one of cyber, river, constellation, console, threads, riso, abyss, concrete or ember).
 * :root[data-scheme='light' | 'dark'] says what a theme is drawn on (absent for System), and
 * :root[data-accent='<id>'] the accent chosen for it, e.g. data-theme='river' data-accent='teal'.
 * In Cyber, --acc and --acc2 hold the accent pair chosen by data-accent 'acid', 'ice' or 'blood'.
 *   --font-ui, --font-mono          interface and message fonts
 *   --bg, --bg-elev, --bg-elev-2, --bg-hover, --bg-active, --bg-input
 *   --border, --border-strong
 *   --fg, --fg-muted, --fg-faint
 *   --accent, --accent-fg, --accent-soft
 *   --danger, --warn, --ok, --teal
 *   --highlight-bg, --highlight-bar  highlighted messages
 *   --sidebar-w, --nicklist-w        column widths (a theme's own default: --sidebar-w-base,
 *                                    --nicklist-w-base)
 *   --k-<region>, --k-<region>-<part>  size factors from Settings → the theme → Text size
 *                                    (e.g. --k-messages-nick), multiplied by Everything: for px
 *   --f-<region>, --f-<region>-<part>  the same factors without Everything: for em
 *   --c-<name>                       WeeChat basic colours (--c-red, --c-lightblue, …)
 *   --t-<n>                          terminal colours 0–15
 *   --r-<option>                     WeeChat colour options (--r-chat_nick_self, …)
 *
 * Stable class hooks:
 *   .sidebar  .sidebar .item  .sidebar .badge  .sidebar section[data-group]
 *   .main header  .timeline  .timeline .row  .timeline .message  .timeline .row.hl
 *   .composer  .nicklist  .dialog
 *   .topbar (or .status-line in Console, .pulse-bar in Constellation)  the bar along the top
 *   .main header .kind  the line above the title ("Channel // libera"), in every theme but
 *                       System, Light and Dark
 *   .texture            the texture drawn over the window, while it is on
 */

/* Example: a wider sidebar and a different accent colour.
:root {
  --sidebar-w: 300px;
  --accent: #e5853b;
}
*/
"#;

/// Create the file from [`TEMPLATE`] unless it exists. Returns its path.
pub fn ensure(path: &Path) -> std::io::Result<PathBuf> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut f) => std::io::Write::write_all(&mut f, TEMPLATE.as_bytes())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    Ok(path.to_owned())
}

/// Watches the style sheet; `on_change` gets its contents (`None` when removed or too big),
/// once per burst of writes. Stops when dropped.
pub struct Watcher {
    _inner: notify::RecommendedWatcher,
}

impl Watcher {
    pub fn start(path: PathBuf, on_change: impl Fn(Option<String>) + Send + 'static) -> notify::Result<Watcher> {
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        std::fs::create_dir_all(&dir).map_err(notify::Error::io)?;
        // What the UI has (or gets from `custom_css()`) when watching starts.
        let mut last = read(&path);
        let (tx, rx) = mpsc::channel::<()>();
        let file = path.file_name().map(ToOwned::to_owned);
        // Editors save by renaming over the file: watch the directory, not the file.
        let mut inner = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res
                && ev.paths.iter().any(|p| p.file_name() == file.as_deref())
            {
                let _ = tx.send(());
            }
        })?;
        inner.watch(&dir, RecursiveMode::NonRecursive)?;
        std::thread::spawn(move || {
            // Ends when the watcher (and with it the sender) is dropped.
            while rx.recv().is_ok() {
                while rx.recv_timeout(Duration::from_millis(150)).is_ok() {}
                let now = read(&path);
                if now != last {
                    on_change(now.clone());
                    last = now;
                }
            }
        });
        Ok(Watcher { _inner: inner })
    }
}

/// Installed font families (`fc-list : family`), sorted, without duplicates. Empty if
/// fontconfig's tools are missing, or take longer than [`FONTS_WITHIN`] (building their
/// cache on a slow disk): Settings shows no list rather than waiting.
#[cfg(desktop)]
pub fn list_fonts() -> Vec<String> {
    let Some(out) = output_within(Command::new("fc-list").args([":", "family"]), FONTS_WITHIN) else { return Vec::new() };
    parse_families(&String::from_utf8_lossy(&out))
}

#[cfg(desktop)]
const FONTS_WITHIN: Duration = Duration::from_secs(5);

/// A command's output, if it ends within `limit`; killed otherwise.
#[cfg(desktop)]
fn output_within(cmd: &mut Command, limit: Duration) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut child = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // Read meanwhile, or a full pipe would hold the command up.
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        stdout.read_to_end(&mut out).map(|_| out)
    });
    let deadline = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()?.ok()
}

/// Parse `fc-list : family` output: one font per line, its family names separated by
/// commas, with `\` escaping (`Goha\-Tibeb Zemen`).
fn parse_families(out: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for line in out.lines() {
        let mut name = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => name.extend(chars.next()),
                ',' => all.push(std::mem::take(&mut name)),
                c => name.push(c),
            }
        }
        all.push(name);
    }
    let mut all: Vec<String> = all.into_iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
    all.sort_by_key(|n| n.to_lowercase());
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_taking_too_long_is_given_up() {
        let started = std::time::Instant::now();
        assert_eq!(output_within(Command::new("sh").args(["-c", "sleep 5"]), Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(output_within(Command::new("sh").args(["-c", "echo hi"]), Duration::from_secs(5)).as_deref(), Some(&b"hi\n"[..]));
        assert_eq!(output_within(&mut Command::new("/nonexistent/fc-list"), Duration::from_secs(1)), None);
    }

    #[test]
    fn font_families_are_unescaped_split_and_deduplicated() {
        let out = "Noto Sans\nFira Sans,Fira Sans Eight\nGoha\\-Tibeb Zemen\nnoto sans mono\nNoto Sans\n\n";
        assert_eq!(parse_families(out), ["Fira Sans", "Fira Sans Eight", "Goha-Tibeb Zemen", "Noto Sans", "noto sans mono"]);
        // The real fontconfig on this machine, if installed.
        let fonts = list_fonts();
        assert!(fonts.windows(2).all(|w| w[0].to_lowercase() <= w[1].to_lowercase()));
    }

    #[test]
    fn env_and_command_line_turn_it_off() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter();
        assert!(!disabled_by(None, args(&["blether"])));
        assert!(disabled_by(None, args(&["blether", "--no-custom-css"])));
        assert!(disabled_by(Some("1".as_ref()), args(&["blether"])));
        assert!(!disabled_by(Some("".as_ref()), args(&["blether"])));
        assert!(!disabled_by(Some("0".as_ref()), args(&["blether"])));
    }

    #[test]
    fn template_is_written_once_and_big_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("blether/custom.css");
        ensure(&p).unwrap();
        assert_eq!(read(&p).as_deref(), Some(TEMPLATE));
        std::fs::write(&p, ".sidebar { color: red }").unwrap();
        ensure(&p).unwrap();
        assert_eq!(read(&p).as_deref(), Some(".sidebar { color: red }"), "an existing file is kept");
        std::fs::write(&p, "a".repeat(MAX_BYTES as usize + 1)).unwrap();
        assert_eq!(read(&p), None);
    }

    #[test]
    fn watcher_reports_saves_including_rename_over() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("custom.css");
        let (tx, rx) = mpsc::channel();
        let _w = Watcher::start(p.clone(), move |css| tx.send(css).unwrap()).unwrap();
        std::fs::write(&p, "a { color: red }").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("a { color: red }"));
        // Like an editor: write elsewhere, rename over.
        let tmp = dir.path().join(".custom.css.swp");
        std::fs::write(&tmp, "a { color: blue }").unwrap();
        std::fs::rename(&tmp, &p).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("a { color: blue }"));
        std::fs::remove_file(&p).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), None);
    }
}
