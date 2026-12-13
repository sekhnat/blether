//! WeeChat's colour codes in a line from the relay.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = weechat_model::color::parse(text);
});
