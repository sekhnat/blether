//! A response from a server (the relay's handshake, previews, uploads).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    weechat_api::http::fuzz_read_response(data);
});
