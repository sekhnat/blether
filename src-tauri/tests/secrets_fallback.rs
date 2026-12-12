//! The fallback file `secrets.json` is replaced whole, with mode 0600, and no temporary
//! file is left beside it. (Own test binary: it sets `XDG_CONFIG_HOME` and
//! `BLETHER_SECRETS` for the whole process.)

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;

use blether_lib::secrets::{self, Backend, Kind};

#[test]
fn fallback_file_is_written_atomically_with_mode_0600() {
    let config = tempfile::tempdir().unwrap();
    // SAFETY: the only test in this binary; nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", config.path());
        std::env::set_var("BLETHER_SECRETS", "file");
    }
    let dir = config.path().join("blether");

    assert_eq!(secrets::set("p1", Kind::Password, "first").unwrap(), Backend::File);
    assert_eq!(secrets::set("p1", Kind::Password, "second").unwrap(), Backend::File);

    let file = dir.join("secrets.json");
    let map: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(map.get("p1:password").map(String::as_str), Some("second"));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!dir.join("secrets.json.tmp").exists(), "temporary file left behind");
    assert_eq!(secrets::get("p1", Kind::Password).as_deref(), Some("second"));

    secrets::delete_kind("p1", Kind::Password);
    assert_eq!(secrets::get("p1", Kind::Password), None);
    assert!(!dir.join("secrets.json.tmp").exists());
}
