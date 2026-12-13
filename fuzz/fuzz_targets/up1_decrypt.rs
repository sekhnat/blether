//! A file downloaded from an Up1 server, with a link's seed.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (&str, &[u8])| {
    let (seed, bytes) = input;
    let _ = up1::decrypt(seed, bytes);
});
