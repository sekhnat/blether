//! Mention history (spec ergonomics-and-history G16): every highlighted line Blether sees is
//! appended to `mentions.jsonl` in Blether's data directory, private to the user (0600,
//! directory 0700), and kept for a number of days. Private messages are not logged.
//!
//! A line can be seen more than once (again in every resync after a reconnect, or as
//! WeeChat's backlog after a restart, with a new line id), so entries are keyed by profile,
//! buffer full name, date and text.

use parking_lot::Mutex;
use std::collections::HashSet;
use std::io::{self, BufRead, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One line that mentioned the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Mention {
    pub profile: String,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    /// Buffer full name (stable across WeeChat restarts) and its short label.
    pub buffer: String,
    pub label: String,
    /// The line id in the WeeChat session that printed it (ids restart with WeeChat).
    pub line_id: i64,
    pub nick: Option<String>,
    pub text: String,
}

type Key = (String, String, i64, String);

fn key(m: &Mention) -> Key {
    (m.profile.clone(), m.buffer.clone(), m.date, m.text.clone())
}

/// `$XDG_DATA_HOME/blether/mentions.jsonl`.
pub fn path() -> PathBuf {
    weechat_local::data_home().join("blether").join("mentions.jsonl")
}

const DAY_MS: i64 = 86_400_000;

pub struct Mentions {
    path: PathBuf,
    /// Keys of the entries in the file.
    seen: Mutex<HashSet<Key>>,
}

impl Mentions {
    /// Open the log, dropping entries older than `days` (0 = keep all).
    pub fn open(path: PathBuf, days: u32, now_ms: i64) -> Mentions {
        let m = Mentions { path, seen: Mutex::new(HashSet::new()) };
        let kept = m.purge(days, now_ms).unwrap_or_else(|e| {
            tracing::warn!("mention history unreadable: {e}");
            Vec::new()
        });
        *m.seen.lock() = kept.iter().map(key).collect();
        m
    }

    /// Add a mention unless it is already there. Returns whether it was added.
    pub fn append(&self, m: &Mention) -> io::Result<bool> {
        let mut seen = self.seen.lock();
        if seen.contains(&key(m)) {
            return Ok(false);
        }
        if let Some(dir) = self.path.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        let mut f = std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(&self.path)?;
        let mut line = serde_json::to_vec(m)?;
        line.push(b'\n');
        f.write_all(&line)?;
        seen.insert(key(m));
        Ok(true)
    }

    /// The mentions of a profile, oldest first, after dropping those older than `days`.
    pub fn load(&self, profile: &str, days: u32, now_ms: i64) -> io::Result<Vec<Mention>> {
        let mut seen = self.seen.lock();
        let mut all = self.read_unlocked(days, now_ms)?;
        *seen = all.iter().map(key).collect();
        all.retain(|m| m.profile == profile);
        all.sort_by_key(|m| m.date);
        Ok(all)
    }

    /// Forget a profile's mentions; the file goes when nothing is left.
    pub fn clear(&self, profile: &str) -> io::Result<()> {
        let mut seen = self.seen.lock();
        let mut all = self.read_all()?;
        all.retain(|m| m.profile != profile);
        self.rewrite(&all)?;
        seen.retain(|k| k.0 != profile);
        Ok(())
    }

    fn purge(&self, days: u32, now_ms: i64) -> io::Result<Vec<Mention>> {
        let _guard = self.seen.lock();
        self.read_unlocked(days, now_ms)
    }

    /// Drop the entries older than `days` (0 keeps all), and forget their keys: what is
    /// remembered of the file stays the size of the file, in a session of weeks.
    pub fn prune(&self, days: u32, now_ms: i64) -> io::Result<()> {
        let mut seen = self.seen.lock();
        let kept = self.read_unlocked(days, now_ms)?;
        *seen = kept.iter().map(key).collect();
        Ok(())
    }

    /// Read everything, rewriting the file when entries are too old, written twice (by two
    /// logs open at once) or unreadable.
    fn read_unlocked(&self, days: u32, now_ms: i64) -> io::Result<Vec<Mention>> {
        let (mut all, bad) = self.read_counting()?;
        let before = all.len();
        if days > 0 {
            let since = now_ms - i64::from(days) * DAY_MS;
            all.retain(|m| m.date >= since);
        }
        let mut keys = HashSet::new();
        all.retain(|m| keys.insert(key(m)));
        if all.len() != before || bad > 0 {
            self.rewrite(&all)?;
        }
        Ok(all)
    }

    fn read_all(&self) -> io::Result<Vec<Mention>> {
        Ok(self.read_counting()?.0)
    }

    /// Entries and the number of lines that could not be read.
    fn read_counting(&self) -> io::Result<(Vec<Mention>, usize)> {
        let f = match std::fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
            Err(e) => return Err(e),
        };
        let mut all = Vec::new();
        let mut bad = 0;
        for line in io::BufReader::new(f).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str(&line) {
                Ok(m) => all.push(m),
                Err(_) => bad += 1,
            }
        }
        Ok((all, bad))
    }

    fn rewrite(&self, all: &[Mention]) -> io::Result<()> {
        if all.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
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
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::*;

    fn mention(profile: &str, buffer: &str, date: i64, text: &str) -> Mention {
        Mention {
            profile: profile.into(),
            date,
            buffer: buffer.into(),
            label: buffer.rsplit('.').next().unwrap().into(),
            line_id: date,
            nick: Some("alice".into()),
            text: text.into(),
        }
    }

    #[test]
    fn pruning_forgets_the_keys_of_what_it_drops() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether/mentions.jsonl");
        let now = 100 * DAY_MS;
        let log = Mentions::open(path.clone(), 30, now);
        let a = mention("p", "irc.libera.#a", now - DAY_MS, "blether: hi");
        let b = mention("p", "irc.libera.#b", now - 2 * DAY_MS, "blether: earlier");
        assert!(log.append(&a).unwrap() && log.append(&b).unwrap());
        assert_eq!(log.seen.lock().len(), 2);
        // A day and a half later in a session that lasts: b is past 30 days.
        let later = now + 28 * DAY_MS + DAY_MS / 2;
        log.prune(30, later).unwrap();
        assert_eq!(*log.seen.lock(), HashSet::from([key(&a)]));
        assert_eq!(log.load("p", 30, later).unwrap(), vec![a.clone()]);
        assert!(!log.append(&a).unwrap(), "what is kept is still known");
    }

    #[test]
    fn appended_once_private_purged_and_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether/mentions.jsonl");
        let now = 100 * DAY_MS;
        let log = Mentions::open(path.clone(), 30, now);
        assert!(log.load("p", 30, now).unwrap().is_empty());

        let old = mention("p", "irc.libera.#a", now - 40 * DAY_MS, "long ago");
        let a = mention("p", "irc.libera.#a", now - DAY_MS, "blether: hi");
        let b = mention("p", "irc.libera.#b", now - 2 * DAY_MS, "blether: earlier");
        let other = mention("q", "irc.oftc.#c", now - DAY_MS, "blether: elsewhere");
        for m in [&old, &a, &b, &other] {
            assert!(log.append(m).unwrap());
        }
        // Seen again (a resync, or WeeChat's backlog with a new line id): not added twice.
        assert!(!log.append(&Mention { line_id: 9, ..a.clone() }).unwrap());

        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);

        // Oldest first, older than 30 days dropped from the file too.
        assert_eq!(log.load("p", 30, now).unwrap(), vec![b.clone(), a.clone()]);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);
        // A reopened log still knows what it has.
        let again = Mentions::open(path.clone(), 30, now);
        assert!(!again.append(&a).unwrap());
        // Written twice (two logs open at once): read once, and the file is put right.
        let twice = std::fs::read_to_string(&path).unwrap();
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(twice.as_bytes()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 6);
        assert_eq!(again.load("p", 30, now).unwrap(), vec![b.clone(), a.clone()]);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);

        // A broken line is skipped (and dropped at the next purge).
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{not json\n").unwrap();
        assert_eq!(again.load("q", 30, now).unwrap(), vec![other.clone()]);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);

        // Clearing one profile keeps the other; clearing the last removes the file.
        again.clear("p").unwrap();
        assert!(again.load("p", 30, now).unwrap().is_empty());
        assert_eq!(again.load("q", 30, now).unwrap().len(), 1);
        assert!(again.append(&a).unwrap(), "cleared mentions can be logged again");
        again.clear("p").unwrap();
        again.clear("q").unwrap();
        assert!(!path.exists());
        // 0 days keeps everything.
        let keep = Mentions::open(path.clone(), 0, now);
        keep.append(&old).unwrap();
        assert_eq!(keep.load("p", 0, now).unwrap(), vec![old]);
    }
}
