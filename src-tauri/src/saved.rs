//! Saved messages (B4): lines the user saved to come back to, kept until unsaved in
//! `saved.jsonl` in Blether's data directory, private to the user. A saved line has the fields
//! of a mention, and is found again the same way: by buffer, date and text (line ids restart
//! with WeeChat).

use parking_lot::Mutex;
use std::io;
use std::path::PathBuf;

use crate::mentions::Mention;

/// `$XDG_DATA_HOME/blether/saved.jsonl`.
pub fn path() -> PathBuf {
    weechat_local::data_home().join("blether").join("saved.jsonl")
}

/// The same saved line: profile, buffer, date and text.
fn same(a: &Mention, b: &Mention) -> bool {
    a.profile == b.profile && a.buffer == b.buffer && a.date == b.date && a.text == b.text
}

pub struct Saved {
    path: PathBuf,
    /// Held while the file is read and rewritten.
    lock: Mutex<()>,
}

impl Saved {
    pub fn new(path: PathBuf) -> Saved {
        Saved { path, lock: Mutex::new(()) }
    }

    /// A profile's saved lines, oldest first.
    pub fn load(&self, profile: &str) -> io::Result<Vec<Mention>> {
        let _guard = self.lock.lock();
        let mut lines: Vec<Mention> = self.read()?.into_iter().filter(|m| m.profile == profile).collect();
        lines.sort_by_key(|m| m.date);
        Ok(lines)
    }

    /// Save a line, unless it is saved already. Returns whether it was added.
    pub fn save(&self, line: &Mention) -> io::Result<bool> {
        let _guard = self.lock.lock();
        let mut all = self.read()?;
        if all.iter().any(|m| same(m, line)) {
            return Ok(false);
        }
        all.push(line.clone());
        self.write(&all)?;
        Ok(true)
    }

    /// Unsave a line. Returns whether it was saved.
    pub fn unsave(&self, line: &Mention) -> io::Result<bool> {
        let _guard = self.lock.lock();
        let mut all = self.read()?;
        let before = all.len();
        all.retain(|m| !same(m, line));
        if all.len() == before {
            return Ok(false);
        }
        self.write(&all)?;
        Ok(true)
    }

    /// Every saved line; lines that cannot be read are left out (and go at the next write).
    fn read(&self) -> io::Result<Vec<Mention>> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn write(&self, all: &[Mention]) -> io::Result<()> {
        let mut bytes = Vec::new();
        for m in all {
            bytes.extend(serde_json::to_vec(m)?);
            bytes.push(b'\n');
        }
        crate::drafts::write_private(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(profile: &str, date: i64, text: &str) -> Mention {
        Mention {
            profile: profile.into(),
            date,
            buffer: "irc.libera.#rust".into(),
            label: "#rust".into(),
            line_id: 7,
            nick: Some("alice".into()),
            text: text.into(),
        }
    }

    #[test]
    fn saves_once_per_line_and_profile_and_unsaves() {
        let dir = tempfile::tempdir().unwrap();
        let saved = Saved::new(dir.path().join("blether/saved.jsonl"));
        assert!(saved.load("a").unwrap().is_empty());
        assert!(saved.save(&line("a", 2, "second")).unwrap());
        assert!(saved.save(&line("a", 1, "first")).unwrap());
        assert!(!saved.save(&Mention { line_id: 99, ..line("a", 1, "first") }).unwrap(), "the same line with a new id");
        assert!(saved.save(&line("b", 1, "first")).unwrap());
        let texts = |p: &str| saved.load(p).unwrap().into_iter().map(|m| m.text).collect::<Vec<_>>();
        assert_eq!(texts("a"), ["first", "second"]);
        assert_eq!(texts("b"), ["first"]);
        assert!(saved.unsave(&line("a", 1, "first")).unwrap());
        assert!(!saved.unsave(&line("a", 1, "first")).unwrap());
        assert_eq!(texts("a"), ["second"]);
        assert_eq!(texts("b"), ["first"]);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir.path().join("blether/saved.jsonl")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
