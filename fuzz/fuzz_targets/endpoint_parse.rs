//! A relay address typed in a connection.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = weechat_api::Endpoint::parse(text);
});
