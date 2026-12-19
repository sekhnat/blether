//! Secret storage: the desktop keyring (Secret Service — KWallet on Plasma 6, GNOME
//! Keyring elsewhere), with a 0600 file fallback when no keyring daemon is available.
//!
//! On Android the store is the app's own, encrypted with a key in the Android Keystore
//! (`mobile::secrets`); the fallback file is only used while it cannot be reached.

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Password,
    TotpSecret,
    /// Password for an SSH login (SSH profiles).
    SshPassword,
    /// Passphrase of the SSH key (SSH profiles).
    SshPassphrase,
    /// Android: the private key Blether keeps for an SSH profile (OpenSSH text).
    SshKey,
    /// WeeChat's `/secure` passphrase, to decrypt its secured data.
    WeechatPassphrase,
}

impl Kind {
    fn suffix(self) -> &'static str {
        match self {
            Kind::Password => "password",
            Kind::TotpSecret => "totp",
            Kind::SshPassword => "ssh-password",
            Kind::SshPassphrase => "ssh-passphrase",
            Kind::SshKey => "ssh-key",
            Kind::WeechatPassphrase => "weechat-passphrase",
        }
    }
}

/// The platform's secret store (the keyring on the desktop).
#[cfg(desktop)]
mod store {
    const SERVICE: &str = "blether";

    /// `BLETHER_SECRETS=file` skips the keyring (development, or desktops without Secret Service).
    fn entry(acct: &str) -> keyring::Result<keyring::Entry> {
        if std::env::var("BLETHER_SECRETS").is_ok_and(|v| v == "file") {
            return Err(keyring::Error::NoStorageAccess("disabled by BLETHER_SECRETS=file".into()));
        }
        keyring::Entry::new(SERVICE, acct)
    }

    pub fn set(acct: &str, value: &str) -> Result<(), String> {
        entry(acct).and_then(|e| e.set_password(value)).map_err(|e| e.to_string())
    }

    pub fn get(acct: &str) -> Option<String> {
        entry(acct).and_then(|e| e.get_password()).ok()
    }

    /// Whether the store can be reached now.
    pub fn available() -> bool {
        matches!(entry("probe:none").and_then(|e| e.get_password()), Ok(_) | Err(keyring::Error::NoEntry))
    }

    pub fn delete(acct: &str) {
        if let Ok(e) = entry(acct) {
            let _ = e.delete_credential();
        }
    }
}

/// The Android Keystore-backed store.
#[cfg(mobile)]
use crate::mobile::secrets as store;

fn account(profile_id: &str, kind: Kind) -> String {
    format!("{profile_id}:{}", kind.suffix())
}

fn fallback_path() -> PathBuf {
    crate::settings::dir().join("secrets.json")
}

/// The secrets of the fallback file: none if there is no file. One that cannot be parsed is
/// moved aside (`secrets.json.bad-<time>`, kept to recover its secrets from) and none are read;
/// an error if it cannot be read, or moved aside, so that it is not written over.
fn read_fallback() -> Result<BTreeMap<String, String>, String> {
    let path = fallback_path();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    match serde_json::from_slice(&bytes) {
        Ok(map) => Ok(map),
        Err(e) => {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let aside = path.with_file_name(format!("secrets.json.bad-{secs}"));
            std::fs::rename(&path, &aside).map_err(|r| format!("{} cannot be read ({e}), nor moved aside: {r}", path.display()))?;
            tracing::error!("{} could not be read ({e}): moved to {}", path.display(), aside.display());
            Ok(BTreeMap::new())
        }
    }
}

/// Written to a temporary file and renamed over the old one, so a crash leaves either
/// the old file or the new one, never an empty one. Callers hold [`FALLBACK`] from reading the
/// file to writing it back.
fn write_fallback(map: &BTreeMap<String, String>) -> std::io::Result<()> {
    crate::drafts::write_private(&fallback_path(), &serde_json::to_vec(map)?)
}

/// Held while the fallback file is read, changed and written back, so that two secrets saved
/// at once are both kept.
static FALLBACK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

fn fallback_lock() -> parking_lot::MutexGuard<'static, ()> {
    FALLBACK.lock()
}

/// Where secrets end up; shown in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Keyring,
    File,
}

pub fn set(profile_id: &str, kind: Kind, value: &str) -> Result<Backend, String> {
    let acct = account(profile_id, kind);
    match store::set(&acct, value) {
        Ok(()) => {
            // Remove any stale fallback copy.
            let _lock = fallback_lock();
            match read_fallback() {
                Ok(mut map) => {
                    if map.remove(&acct).is_some() {
                        let _ = write_fallback(&map);
                    }
                }
                Err(e) => tracing::warn!("{e}"),
            }
            Ok(Backend::Keyring)
        }
        Err(e) => {
            tracing::warn!("secret store unavailable ({e}); storing secret in {}", fallback_path().display());
            let _lock = fallback_lock();
            let mut map = read_fallback()?;
            map.insert(acct, value.to_owned());
            write_fallback(&map).map_err(|e| e.to_string())?;
            Ok(Backend::File)
        }
    }
}

pub fn get(profile_id: &str, kind: Kind) -> Option<String> {
    let acct = account(profile_id, kind);
    if let Some(v) = store::get(&acct) {
        return Some(v);
    }
    match read_fallback() {
        Ok(map) => map.get(&acct).cloned(),
        Err(e) => {
            tracing::warn!("{e}");
            None
        }
    }
}

/// Where [`set`] would store a secret now: the keyring if it can be reached.
pub fn probe() -> Backend {
    if store::available() { Backend::Keyring } else { Backend::File }
}

/// Save `value`, returning the secret it replaces, to give to [`restore`] if what it was for
/// fails.
pub fn replace(profile_id: &str, kind: Kind, value: &str) -> Result<Option<String>, String> {
    let old = get(profile_id, kind);
    set(profile_id, kind, value)?;
    Ok(old)
}

/// Put back what [`replace`] returned: the old secret, or none.
pub fn restore(profile_id: &str, kind: Kind, old: Option<String>) {
    match old {
        Some(old) => {
            if let Err(e) = set(profile_id, kind, &old) {
                tracing::warn!("cannot put the previous secret back: {e}");
            }
        }
        None => delete_kind(profile_id, kind),
    }
}

pub fn delete(profile_id: &str) {
    for kind in [Kind::Password, Kind::TotpSecret, Kind::SshPassword, Kind::SshPassphrase, Kind::SshKey, Kind::WeechatPassphrase] {
        delete_kind(profile_id, kind);
    }
}

pub fn delete_kind(profile_id: &str, kind: Kind) {
    let acct = account(profile_id, kind);
    store::delete(&acct);
    let _lock = fallback_lock();
    match read_fallback() {
        Ok(mut map) => {
            if map.remove(&acct).is_some() {
                let _ = write_fallback(&map);
            }
        }
        Err(e) => tracing::warn!("{e}"),
    }
}

/// Move the secrets kept in the fallback file into the store, where it can be reached now.
#[cfg_attr(desktop, allow(dead_code))]
pub fn move_fallback_to_store() {
    let _lock = fallback_lock();
    let mut map = match read_fallback() {
        Ok(map) => map,
        Err(e) => return tracing::warn!("{e}"),
    };
    if map.is_empty() || !store::available() {
        return;
    }
    map.retain(|acct, value| store::set(acct, value).is_err());
    if let Err(e) = write_fallback(&map) {
        tracing::warn!("cannot rewrite {}: {e}", fallback_path().display());
    }
}
