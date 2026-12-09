//! Secret storage: the desktop keyring (Secret Service — KWallet on Plasma 6, GNOME
//! Keyring elsewhere), with a 0600 file fallback when no keyring daemon is available.

use std::collections::BTreeMap;
use std::path::PathBuf;

const SERVICE: &str = "blether";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Password,
    TotpSecret,
    /// Password for an SSH login (SSH profiles).
    SshPassword,
    /// Passphrase of the SSH key (SSH profiles).
    SshPassphrase,
}

impl Kind {
    fn suffix(self) -> &'static str {
        match self {
            Kind::Password => "password",
            Kind::TotpSecret => "totp",
            Kind::SshPassword => "ssh-password",
            Kind::SshPassphrase => "ssh-passphrase",
        }
    }
}

/// `BLETHER_SECRETS=file` skips the keyring (development, or desktops without Secret Service).
fn entry(acct: &str) -> keyring::Result<keyring::Entry> {
    if std::env::var("BLETHER_SECRETS").is_ok_and(|v| v == "file") {
        return Err(keyring::Error::NoStorageAccess("disabled by BLETHER_SECRETS=file".into()));
    }
    keyring::Entry::new(SERVICE, acct)
}

fn account(profile_id: &str, kind: Kind) -> String {
    format!("{profile_id}:{}", kind.suffix())
}

fn fallback_path() -> PathBuf {
    crate::settings::dir().join("secrets.json")
}

fn read_fallback() -> BTreeMap<String, String> {
    std::fs::read(fallback_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_fallback(map: &BTreeMap<String, String>) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::create_dir_all(crate::settings::dir())?;
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(fallback_path())?;
    f.write_all(&serde_json::to_vec(map)?)
}

/// Where secrets end up; shown in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Keyring,
    File,
}

pub fn set(profile_id: &str, kind: Kind, value: &str) -> Result<Backend, String> {
    let acct = account(profile_id, kind);
    match entry(&acct).and_then(|e| e.set_password(value)) {
        Ok(()) => {
            // Remove any stale fallback copy.
            let mut map = read_fallback();
            if map.remove(&acct).is_some() {
                let _ = write_fallback(&map);
            }
            Ok(Backend::Keyring)
        }
        Err(e) => {
            tracing::warn!("keyring unavailable ({e}); storing secret in {}", fallback_path().display());
            let mut map = read_fallback();
            map.insert(acct, value.to_owned());
            write_fallback(&map).map_err(|e| e.to_string())?;
            Ok(Backend::File)
        }
    }
}

pub fn get(profile_id: &str, kind: Kind) -> Option<String> {
    let acct = account(profile_id, kind);
    if let Ok(v) = entry(&acct).and_then(|e| e.get_password()) {
        return Some(v);
    }
    read_fallback().get(&acct).cloned()
}

/// Where [`set`] would store a secret now: the keyring if it can be reached.
pub fn probe() -> Backend {
    match entry("probe:none").and_then(|e| e.get_password()) {
        Ok(_) | Err(keyring::Error::NoEntry) => Backend::Keyring,
        Err(_) => Backend::File,
    }
}

pub fn delete(profile_id: &str) {
    for kind in [Kind::Password, Kind::TotpSecret, Kind::SshPassword, Kind::SshPassphrase] {
        delete_kind(profile_id, kind);
    }
}

pub fn delete_kind(profile_id: &str, kind: Kind) {
    let acct = account(profile_id, kind);
    if let Ok(e) = entry(&acct) {
        let _ = e.delete_credential();
    }
    let mut map = read_fallback();
    if map.remove(&acct).is_some() {
        let _ = write_fallback(&map);
    }
}
