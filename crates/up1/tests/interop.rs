//! Interop with share.riseup.net's own client code (pinned in `tests/riseup/`, run in node):
//! for the same seed, Blether's ciphertext equals Riseup's byte for byte, and each side
//! decrypts the other's, at every SJCL CCM length-field boundary up to the 50 MB limit.

use std::path::{Path, PathBuf};
use std::process::Command;

fn node() -> Option<&'static str> {
    Command::new("node").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "node")
}

fn harness() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/riseup/riseup.mjs")
}

fn run(args: &[&str]) -> serde_json::Value {
    let out = Command::new("node")
        .arg("--max-old-space-size=4096")
        .arg(harness())
        .args(args)
        .output()
        .expect("run node");
    assert!(out.status.success(), "node {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("JSON from the harness")
}

/// Deterministic test data.
fn data(len: usize, mut x: u64) -> Vec<u8> {
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn check(case: usize, file: &[u8], mime: &str, name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n).to_str().unwrap().to_owned();
    let seed: [u8; 16] = std::array::from_fn(|i| (case * 16 + i) as u8 ^ 0x5a);
    let ours = up1::encrypt_with_seed(&seed, file, mime, name).unwrap();
    std::fs::write(p("file"), file).unwrap();
    std::fs::write(p("ours"), &ours.data).unwrap();

    // Riseup encrypts the same: identical ciphertext and ident.
    let theirs = run(&["encrypt", &p("file"), mime, name, &ours.seed, &p("theirs")]);
    assert_eq!(theirs["seed"], ours.seed.as_str());
    assert_eq!(theirs["ident"], ours.ident.as_str());
    let their_data = std::fs::read(p("theirs")).unwrap();
    assert!(their_data == ours.data, "case {case} ({} bytes): ciphertexts differ", file.len());

    // Riseup decrypts ours (as served, with the UP1 header).
    let mut served = b"UP1\0".to_vec();
    served.extend_from_slice(&ours.data);
    std::fs::write(p("served"), &served).unwrap();
    let dec = run(&["decrypt", &p("served"), &ours.seed, &p("plain")]);
    assert_eq!(dec["header"]["mime"], mime);
    assert_eq!(dec["header"]["name"], name);
    assert!(std::fs::read(p("plain")).unwrap() == file, "case {case}: Riseup's decryption differs");

    // And we decrypt theirs.
    let back = up1::decrypt(&ours.seed, &their_data).unwrap();
    assert_eq!((back.mime.as_str(), back.name.as_str()), (mime, name));
    assert!(back.data == file, "case {case}: our decryption differs");
}

#[test]
fn matches_riseup_client_at_every_length_boundary() {
    if !weechat_testkit::require("node", node().is_some()) {
        return;
    }
    let (mime, name) = ("application/octet-stream", "data.bin");
    // SJCL chooses the CCM length field from the whole plaintext (header + 2 + file).
    let header = up1::plaintext(&[], mime, name).len();
    let sizes = [
        0,
        65_535 - header,
        65_536 - header,
        (1 << 24) - 1 - header,
        (1 << 24) - header,
        (1 << 24) + 1 - header,
        up1::MAX_BYTES,
    ];
    for (i, len) in sizes.into_iter().enumerate() {
        check(i, &data(len, i as u64 + 1), mime, name);
    }
}

#[test]
fn matches_riseup_client_for_unicode_names() {
    if !weechat_testkit::require("node", node().is_some()) {
        return;
    }
    check(100, b"\x89PNG not really", "image/png", "Été 2026 – ☀️ “sun”.png");
}
