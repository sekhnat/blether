//! Loading `settings.json` never loses it: one that cannot be read is kept aside, so saving
//! the defaults does not replace the user's profiles. (Own test binary: it sets
//! `XDG_CONFIG_HOME` for the whole process.)

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use blether_lib::settings::Settings;

#[test]
fn unreadable_settings_are_kept_aside() {
    let config = tempfile::tempdir().unwrap();
    // SAFETY: the only test in this binary; nothing else reads the environment meanwhile.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", config.path()) };
    let dir = config.path().join("blether");
    std::fs::create_dir_all(&dir).unwrap();
    // A value this version does not know (e.g. written by a newer Blether).
    let original = r#"{"version":1,"profiles":[{"id":"p1","name":"Mine","target":{"type":"from_the_future"}}]}"#;
    std::fs::write(dir.join("settings.json"), original).unwrap();

    let s = Settings::load();
    assert!(s.profiles.is_empty(), "defaults when unreadable");
    s.save().unwrap();

    let kept: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("settings.json.unreadable-"))
        .collect();
    assert_eq!(kept.len(), 1, "kept aside: {kept:?}");
    assert_eq!(std::fs::read_to_string(dir.join(&kept[0])).unwrap(), original);
}
