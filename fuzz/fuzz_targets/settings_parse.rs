//! A settings file to import.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = blether_lib::settings_io::parse(data);
});
