//! Export and import of settings (spec ergonomics-and-history G22). The file has
//! `settings.json`'s format, without what only makes sense on this computer (the last
//! profile and buffers, when the Mentions view was opened) and without any secret: passwords
//! live in the keyring or `secrets.json`, never in settings, and the Up1 API key is left out.

use std::path::Path;

use serde::Serialize;

use crate::settings::{Prefs, Settings};

/// What an exported file holds.
pub fn exported(s: &Settings) -> Settings {
    let mut out = Settings {
        version: s.version,
        profiles: s.profiles.clone(),
        prefs: s.prefs.clone(),
        pins: s.pins.clone(),
        media_overrides: s.media_overrides.clone(),
        notify_overrides: s.notify_overrides.clone(),
        watch: s.watch.clone(),
        ..Settings::default()
    };
    // The secrets stay here: an imported profile asks for them.
    for p in &mut out.profiles {
        p.has_totp_secret = false;
        p.has_ssh_secret = false;
        p.has_secure_passphrase = false;
    }
    out.prefs.upload_up1_api_key = Prefs::default().upload_up1_api_key;
    out
}

/// Read an exported (or any `settings.json`) file, upgraded like settings on start.
pub fn read(path: &Path) -> Result<Settings, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes)
}

/// A settings file's contents (as [`read`]).
pub fn parse(bytes: &[u8]) -> Result<Settings, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "This is not a Blether settings file.".to_owned())?;
    if !value.get("profiles").is_some_and(|p| p.is_array()) && !value.get("prefs").is_some_and(|p| p.is_object()) {
        return Err("This is not a Blether settings file.".into());
    }
    let mut s: Settings = serde_json::from_value(value).map_err(|e| format!("This settings file cannot be read: {e}"))?;
    s.prefs.fold_legacy_cyber();
    s.migrate();
    Ok(s)
}

/// A profile in a file to import, and whether one with its id exists here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportProfile {
    pub id: String,
    pub name: String,
    pub exists: bool,
}

pub fn preview(here: &Settings, file: &Settings) -> Vec<ImportProfile> {
    file.profiles
        .iter()
        .map(|p| ImportProfile { id: p.id.clone(), name: p.name.clone(), exists: here.profile(&p.id).is_some() })
        .collect()
}

/// Merge `file` into `here`: profiles not present are added, those present are replaced
/// when their id is in `replace` (else kept); a profile added or replaced brings its pins,
/// overrides and watched nicks. With `prefs`, the preferences are replaced too (the Up1
/// API key stays). Secrets saved here for a replaced profile stay usable.
pub fn merge(here: &mut Settings, mut file: Settings, replace: &[String], prefs: bool) {
    for mut p in std::mem::take(&mut file.profiles) {
        match here.profiles.iter().position(|x| x.id == p.id) {
            Some(i) if replace.contains(&p.id) => {
                let old = &here.profiles[i];
                p.has_totp_secret = old.has_totp_secret;
                p.has_ssh_secret = old.has_ssh_secret;
                p.has_secure_passphrase = old.has_secure_passphrase;
                here.profiles[i] = p.clone();
            }
            Some(_) => continue,
            None => {
                p.has_totp_secret = false;
                p.has_ssh_secret = false;
                p.has_secure_passphrase = false;
                here.profiles.push(p.clone());
            }
        }
        take(&mut here.pins, &mut file.pins, &p.id);
        take(&mut here.media_overrides, &mut file.media_overrides, &p.id);
        take(&mut here.notify_overrides, &mut file.notify_overrides, &p.id);
        take(&mut here.watch, &mut file.watch, &p.id);
    }
    if prefs {
        let key = std::mem::take(&mut here.prefs.upload_up1_api_key);
        here.prefs = file.prefs;
        here.prefs.upload_up1_api_key = key;
    }
}

/// The file's entry for a profile replaces this computer's (none in the file: none here).
fn take<V>(here: &mut std::collections::HashMap<String, V>, file: &mut std::collections::HashMap<String, V>, id: &str) {
    match file.remove(id) {
        Some(v) => here.insert(id.to_owned(), v),
        None => here.remove(id),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{NotifyOverride, Profile, Target};

    fn profile(id: &str, name: &str) -> Profile {
        Profile {
            id: id.into(),
            name: name.into(),
            target: Target::Remote { url: format!("https://{id}.example.org:9001"), pinned_cert: None, proxy: None },
            has_totp_secret: true,
            remember_password: true,
            has_ssh_secret: true,
            has_secure_passphrase: true,
            onboarded: false,
            history: true,
        }
    }

    fn here() -> Settings {
        let mut s = Settings { version: crate::settings::VERSION, profiles: vec![profile("a", "A"), profile("b", "B")], ..Settings::default() };
        s.last_profile = Some("a".into());
        s.last_buffer.insert("a".into(), "irc.libera.#a".into());
        s.mentions_seen.insert("a".into(), 5);
        s.pins.insert("a".into(), vec!["irc.libera.#a".into()]);
        s.watch.insert("b".into(), vec!["bob".into()]);
        s.notify_overrides.entry("b".into()).or_default().insert("irc.libera.#b".into(), NotifyOverride::Mute);
        s.prefs.upload_up1_api_key = "my own key".into();
        s.prefs.history_days = 7;
        s
    }

    #[test]
    fn export_round_trips_without_secrets_or_what_belongs_here() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.json");
        let s = here();
        std::fs::write(&path, serde_json::to_vec_pretty(&exported(&s)).unwrap()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("my own key"));
        let back = read(&path).unwrap();
        assert_eq!(back.profiles.len(), 2);
        assert!(back.profiles.iter().all(|p| !p.has_totp_secret && !p.has_ssh_secret && !p.has_secure_passphrase && p.history));
        assert_eq!((back.last_profile, back.last_buffer.len(), back.mentions_seen.len()), (None, 0, 0));
        assert_eq!(back.pins, s.pins);
        assert_eq!(back.watch, s.watch);
        assert_eq!(back.notify_overrides, s.notify_overrides);
        assert_eq!(back.prefs.history_days, 7);
        assert_eq!(back.prefs.upload_up1_api_key, Prefs::default().upload_up1_api_key);

        std::fs::write(&path, b"[1, 2]").unwrap();
        assert!(read(&path).unwrap_err().contains("not a Blether settings file"));
        std::fs::write(&path, b"{\"theme\": 3}").unwrap();
        assert!(read(&path).is_err());
    }

    #[test]
    fn import_adds_new_profiles_and_replaces_or_keeps_the_others() {
        let mut file = exported(&here());
        file.profiles[0].name = "A from the file".into();
        file.profiles[1].name = "B from the file".into();
        file.profiles.push(profile("c", "C"));
        file.pins.insert("c".into(), vec!["irc.oftc.#c".into()]);
        file.pins.remove("a");
        file.watch.insert("b".into(), vec!["carol".into()]);
        file.notify_overrides.remove("b");
        file.prefs.history_days = 30;
        file.prefs.upload_up1_api_key = "theirs".into();
        assert_eq!(
            preview(&here(), &file).iter().map(|p| (p.id.as_str(), p.exists)).collect::<Vec<_>>(),
            [("a", true), ("b", true), ("c", false)]
        );

        // Keep everything that exists, keep the preferences.
        let mut s = here();
        merge(&mut s, file.clone(), &[], false);
        assert_eq!(s.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        assert!(!s.profile("c").unwrap().has_totp_secret, "no secret came with it");
        assert_eq!(s.pins["c"], ["irc.oftc.#c"]);
        assert_eq!(s.pins["a"], ["irc.libera.#a"], "kept");
        assert_eq!(s.watch["b"], ["bob"]);
        assert_eq!(s.prefs.history_days, 7);

        // Replace B and the preferences.
        let mut s = here();
        merge(&mut s, file, &["b".into()], true);
        let b = s.profile("b").unwrap();
        assert_eq!(b.name, "B from the file");
        assert!(b.has_totp_secret, "the secret saved here still works");
        assert_eq!(s.profile("a").unwrap().name, "A");
        assert_eq!(s.watch["b"], ["carol"]);
        assert!(!s.notify_overrides.contains_key("b"), "B's overrides are the file's: none");
        assert_eq!(s.prefs.history_days, 30);
        assert_eq!(s.prefs.upload_up1_api_key, "my own key");
        assert_eq!(s.last_profile.as_deref(), Some("a"));
    }
}
