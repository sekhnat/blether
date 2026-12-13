//! An irc:// or ircs:// link from another app.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = blether_lib::irc_link::parse_irc_link(text);
});
