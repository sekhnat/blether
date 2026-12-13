//! A TOTP secret (base32) kept for a connection, at any time.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (u64, &str)| {
    let (time, secret) = input;
    let _ = weechat_api::auth::totp_code(secret, time);
});
