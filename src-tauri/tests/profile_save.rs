//! Saving a profile with its secrets: a TOTP secret that is not one is refused before anything
//! is written, and settings that cannot be saved leave every secret as it was. (Own test
//! binary: it sets `XDG_CONFIG_HOME` and `BLETHER_SECRETS` for the whole process.)

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use blether_lib::profiles::{self, ProfileInput};
use blether_lib::secrets::{self, Kind};
use blether_lib::settings::{Settings, Target};
use parking_lot::Mutex;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn config_dir() -> PathBuf {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| {
        let config = tempfile::tempdir().unwrap();
        // SAFETY: under the OnceLock, before any test reads the environment.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", config.path());
            std::env::set_var("BLETHER_SECRETS", "file");
        }
        config
    })
    .path()
    .join("blether")
}

fn input(id: &str) -> ProfileInput {
    ProfileInput {
        id: Some(id.into()),
        name: "relay".into(),
        target: Target::Remote { url: "https://relay.example:9000".into(), pinned_cert: None, proxy: None },
        remember_password: true,
    }
}

const TOTP: &str = "JBSWY3DPEHPK3PXP";

#[test]
fn a_bad_totp_secret_writes_nothing() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _ = config_dir();
    let settings = Mutex::new(Settings::default());
    let e = profiles::save(&settings, input("p1"), Some("new password".into()), Some("not base32 !".into()), None).unwrap_err();
    assert!(!e.is_empty());
    assert_eq!(secrets::get("p1", Kind::Password), None, "the password was not written");
    assert!(settings.lock().profiles.is_empty());
}

#[test]
fn settings_that_cannot_be_saved_keep_every_secret() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = config_dir();
    let settings = Mutex::new(Settings::default());
    profiles::save(&settings, input("p2"), Some("old password".into()), Some(TOTP.into()), None).unwrap();
    let saved = settings.lock().clone();

    // settings.json cannot be replaced (a folder in its place).
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    let blocked = Blocked(dir.join("settings.json"));

    let e = profiles::save(&settings, ProfileInput { remember_password: false, ..input("p2") }, None, Some(String::new()), None).unwrap_err();
    assert!(e.contains("settings"), "{e}");
    assert_eq!(secrets::get("p2", Kind::Password).as_deref(), Some("old password"), "not forgotten before the save");
    assert_eq!(secrets::get("p2", Kind::TotpSecret).as_deref(), Some(TOTP));
    assert_eq!(*settings.lock(), saved, "the settings held are as before");

    let e = profiles::save(&settings, input("p2"), Some("new password".into()), None, None).unwrap_err();
    assert!(e.contains("settings"), "{e}");
    assert_eq!(secrets::get("p2", Kind::Password).as_deref(), Some("old password"), "the new one taken back");

    drop(blocked);
    let p = profiles::save(&settings, ProfileInput { remember_password: false, ..input("p2") }, None, Some(String::new()), None).unwrap();
    assert!(!p.has_totp_secret);
    assert_eq!(secrets::get("p2", Kind::Password), None, "forgotten once saved");
    assert_eq!(secrets::get("p2", Kind::TotpSecret), None);
}

/// Removes the folder put in the file's place when dropped.
struct Blocked(PathBuf);

impl Drop for Blocked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}
