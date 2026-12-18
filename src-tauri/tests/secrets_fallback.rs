//! The fallback file `secrets.json`: replaced whole, with mode 0600, no temporary file left
//! beside it, and nothing lost when written from several threads at once. (Own test binary:
//! it sets `XDG_CONFIG_HOME` and `BLETHER_SECRETS` for the whole process.)

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use blether_lib::secrets::{self, Backend, Kind};

/// The tests share one file: one at a time, so each sees only its own changes.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The configuration directory of this binary's tests (set up once, before any reads it).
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
    .to_owned()
}

#[test]
fn fallback_file_is_written_atomically_with_mode_0600() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = config_dir().join("blether");

    assert_eq!(secrets::set("p1", Kind::Password, "first").unwrap(), Backend::File);
    assert_eq!(secrets::set("p1", Kind::Password, "second").unwrap(), Backend::File);

    let file = dir.join("secrets.json");
    let map: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(map.get("p1:password").map(String::as_str), Some("second"));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(files(&dir), ["secrets.json"], "temporary file left behind");
    assert_eq!(secrets::get("p1", Kind::Password).as_deref(), Some("second"));

    secrets::delete_kind("p1", Kind::Password);
    assert_eq!(secrets::get("p1", Kind::Password), None);
    assert_eq!(files(&dir), ["secrets.json"]);
}

fn files(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn secrets_saved_at_once_are_all_kept() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    config_dir();
    let threads: Vec<_> = (0..16)
        .map(|i| {
            std::thread::spawn(move || {
                for kind in [Kind::Password, Kind::TotpSecret, Kind::SshPassword] {
                    secrets::set(&format!("c{i}"), kind, &format!("secret {i}")).unwrap();
                }
                secrets::delete_kind(&format!("c{i}"), Kind::SshPassword);
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    for i in 0..16 {
        let id = format!("c{i}");
        assert_eq!(secrets::get(&id, Kind::Password), Some(format!("secret {i}")), "{id}");
        assert_eq!(secrets::get(&id, Kind::TotpSecret), Some(format!("secret {i}")), "{id}");
        assert_eq!(secrets::get(&id, Kind::SshPassword), None, "{id}");
        secrets::delete(&id);
    }
}

#[test]
fn a_replaced_secret_is_put_back_or_removed() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    config_dir();
    assert_eq!(secrets::replace("r1", Kind::TotpSecret, "new").unwrap(), None);
    secrets::restore("r1", Kind::TotpSecret, None);
    assert_eq!(secrets::get("r1", Kind::TotpSecret), None, "none before: none again");

    secrets::set("r1", Kind::Password, "good").unwrap();
    let old = secrets::replace("r1", Kind::Password, "refused").unwrap();
    assert_eq!(old.as_deref(), Some("good"));
    assert_eq!(secrets::get("r1", Kind::Password).as_deref(), Some("refused"));
    secrets::restore("r1", Kind::Password, old);
    assert_eq!(secrets::get("r1", Kind::Password).as_deref(), Some("good"));
    secrets::delete("r1");
}
