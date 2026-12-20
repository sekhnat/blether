//! Export and import of settings (spec ergonomics-and-history G22). The file has
//! `settings.json`'s format, without what only makes sense on this computer (the last
//! profile and buffers, when the Mentions view was opened) and without any secret: passwords
//! live in the keyring or `secrets.json`, never in settings, and the Up1 API key is left out.

use std::path::Path;

use serde::Serialize;

use crate::settings::{Prefs, Profile, Settings, Target};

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
    /// Where it connects, in a few words.
    pub target: String,
    /// Its `ssh -o` options that run commands or give the server access to this computer
    /// ([`risky_options`]): the profile is imported only if the user accepts them.
    pub risky_options: Vec<String>,
}

/// SSH options that run a command or load code on this computer, or open it to the server.
/// A settings file from elsewhere may carry them; they are shown before it is imported.
const RISKY_SSH_OPTIONS: &[&str] = &[
    "proxycommand",
    "localcommand",
    "permitlocalcommand",
    "knownhostscommand",
    "match",
    "include",
    "pkcs11provider",
    "securitykeyprovider",
    "forwardagent",
    "forwardx11",
    "forwardx11trusted",
    "remoteforward",
    "localforward",
    "dynamicforward",
    "tunnel",
];

/// A profile's SSH options among [`RISKY_SSH_OPTIONS`] (`Key=value` or `Key value`, any case).
pub fn risky_options(p: &Profile) -> Vec<String> {
    let Target::Ssh { options, .. } = &p.target else { return Vec::new() };
    options
        .iter()
        .filter(|o| {
            let key = o.trim_start().split(|c: char| c == '=' || c.is_whitespace()).next().unwrap_or("");
            RISKY_SSH_OPTIONS.contains(&key.to_ascii_lowercase().as_str())
        })
        .cloned()
        .collect()
}

fn describe(target: &Target) -> String {
    match target {
        Target::Remote { url, .. } => url.clone(),
        Target::Unix { path } => format!("UNIX socket {path}"),
        Target::Ssh { destination, port, remote_socket, remote_port, .. } => {
            let host = match port {
                Some(p) => format!("{destination} (port {p})"),
                None => destination.clone(),
            };
            match (remote_socket.as_deref().filter(|s| !s.is_empty()), remote_port) {
                (Some(sock), _) => format!("SSH to {host}, socket {sock}"),
                (None, Some(p)) => format!("SSH to {host}, relay port {p}"),
                (None, None) => format!("SSH to {host}"),
            }
        }
        Target::Managed { .. } => "WeeChat on this computer".to_owned(),
    }
}

pub fn preview(here: &Settings, file: &Settings) -> Vec<ImportProfile> {
    file.profiles
        .iter()
        .map(|p| ImportProfile {
            id: p.id.clone(),
            name: p.name.clone(),
            exists: here.profile(&p.id).is_some(),
            target: describe(&p.target),
            risky_options: risky_options(p),
        })
        .collect()
}

/// Merge `file` into `here`: profiles not present are added, those present are replaced
/// when their id is in `replace` (else kept); a profile added or replaced brings its pins,
/// overrides and watched nicks. A profile with [`risky_options`] is skipped unless its id is
/// in `accept_risky`. With `prefs`, the preferences are replaced too (the Up1 API key
/// stays, for the same Up1 server only). Secrets saved here for a replaced profile stay usable. Returns the preferences
/// before, to act on what changed (`save_prefs`).
pub fn merge(here: &mut Settings, mut file: Settings, replace: &[String], accept_risky: &[String], prefs: bool) -> Prefs {
    let before = here.prefs.clone();
    for mut p in std::mem::take(&mut file.profiles) {
        if !risky_options(&p).is_empty() && !accept_risky.contains(&p.id) {
            continue;
        }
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
        // The key saved here is for this server: sent with the next upload, it must not go
        // to another a file names (share.riseup.net's is public).
        let key = std::mem::take(&mut here.prefs.upload_up1_api_key);
        let same = up1::Server::new(&here.prefs.upload_up1_server, "").is_ok_and(|s| s.is(&file.prefs.upload_up1_server));
        here.prefs = file.prefs;
        here.prefs.upload_up1_api_key = if same {
            key
        } else if up1::Server::riseup().is(&here.prefs.upload_up1_server) {
            up1::RISEUP_API_KEY.into()
        } else {
            String::new()
        };
    }
    before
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
        s.open_profiles = vec!["a".into()];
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
        assert_eq!((back.open_profiles.len(), back.last_buffer.len(), back.mentions_seen.len()), (0, 0, 0));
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
        merge(&mut s, file.clone(), &[], &[], false);
        assert_eq!(s.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        assert!(!s.profile("c").unwrap().has_totp_secret, "no secret came with it");
        assert_eq!(s.pins["c"], ["irc.oftc.#c"]);
        assert_eq!(s.pins["a"], ["irc.libera.#a"], "kept");
        assert_eq!(s.watch["b"], ["bob"]);
        assert_eq!(s.prefs.history_days, 7);

        // Replace B and the preferences: the ones before are returned, as what changed
        // (the history kept for fewer days, to purge) can no longer be seen in `s`.
        let mut s = here();
        let before = merge(&mut s, file, &["b".into()], &[], true);
        assert_eq!(before.history_days, 7);
        let b = s.profile("b").unwrap();
        assert_eq!(b.name, "B from the file");
        assert!(b.has_totp_secret, "the secret saved here still works");
        assert_eq!(s.profile("a").unwrap().name, "A");
        assert_eq!(s.watch["b"], ["carol"]);
        assert!(!s.notify_overrides.contains_key("b"), "B's overrides are the file's: none");
        assert_eq!(s.prefs.history_days, 30);
        assert_eq!(s.prefs.upload_up1_api_key, "my own key");
        assert_eq!(s.open_profiles, ["a"]);
    }

    /// The Up1 API key saved here is for its server: a file naming another one does not get it
    /// (it would be sent there with the next upload).
    #[test]
    fn importing_another_up1_server_does_not_give_it_the_key() {
        let mut file = exported(&here());
        file.prefs.upload_up1_server = "https://up.example.org/".into();
        let mut s = here();
        merge(&mut s, file.clone(), &[], &[], true);
        assert_eq!(s.prefs.upload_up1_server, "https://up.example.org/");
        assert_eq!(s.prefs.upload_up1_api_key, "", "to be entered for that server");

        let mut s = here();
        s.prefs.upload_up1_server = "https://up.example.org".into();
        file.prefs.upload_up1_server = up1::RISEUP.into();
        merge(&mut s, file.clone(), &[], &[], true);
        assert_eq!(s.prefs.upload_up1_api_key, up1::RISEUP_API_KEY, "share.riseup.net's public key");

        let mut s = here();
        file.prefs.upload_up1_server = up1::RISEUP.to_uppercase();
        merge(&mut s, file, &[], &[], true);
        assert_eq!(s.prefs.upload_up1_api_key, "my own key", "the same server keeps it");
    }

    fn ssh(id: &str, options: &[&str]) -> Profile {
        Profile {
            target: Target::Ssh {
                destination: "irc@example.org".into(),
                port: Some(2222),
                remote_socket: None,
                remote_port: Some(9001),
                options: options.iter().map(|o| (*o).to_owned()).collect(),
                host_key: None,
                public_key: None,
            },
            ..profile(id, id)
        }
    }

    #[test]
    fn ssh_options_that_run_commands_are_shown_and_must_be_accepted() {
        let risky = ssh("r", &["IdentityFile=~/.ssh/irc", "proxycommand=nc %h %p", "  LocalCommand touch /tmp/x", "Match exec true", "ForwardAgent yes"]);
        assert_eq!(risky_options(&risky), ["proxycommand=nc %h %p", "  LocalCommand touch /tmp/x", "Match exec true", "ForwardAgent yes"]);
        let plain = ssh("p", &["IdentityFile=~/.ssh/irc", "ProxyJump=bastion", "ProxyCommandish=1"]);
        assert!(risky_options(&plain).is_empty());

        let mut file = exported(&here());
        file.profiles = vec![risky.clone(), plain, ssh("a", &["ProxyCommand=sh -c 'id'"])];
        let shown = preview(&here(), &file);
        assert_eq!(shown[0].target, "SSH to irc@example.org (port 2222), relay port 9001");
        assert_eq!(shown[0].risky_options.len(), 4);
        assert_eq!(shown[2].risky_options, ["ProxyCommand=sh -c 'id'"]);

        // Not accepted: skipped, even when chosen to replace one here.
        let mut s = here();
        merge(&mut s, file.clone(), &["a".into()], &[], false);
        assert_eq!(s.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a", "b", "p"]);
        assert!(matches!(s.profile("a").unwrap().target, Target::Remote { .. }), "kept as it was");

        // Accepted: imported with them.
        let mut s = here();
        merge(&mut s, file, &["a".into()], &["r".into(), "a".into()], false);
        assert_eq!(s.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a", "b", "r", "p"]);
        assert_eq!(s.profile("r").unwrap().target, risky.target);
        assert!(matches!(s.profile("a").unwrap().target, Target::Ssh { .. }));
    }
}
