//! A frame from the relay's WebSocket, as JSON.
#![no_main]
use libfuzzer_sys::fuzz_target;
use weechat_api::event::{Event, RawFrame};

fuzz_target!(|data: &[u8]| {
    if let Ok(frame) = serde_json::from_slice::<RawFrame>(data) {
        let _ = Event::from_frame(frame);
    }
});
