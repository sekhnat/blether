//! A real IRC server for the e2e suites: prints `{"port": …}` (or `null` when podman or the
//! image is unavailable) and runs until stdin closes.
//!
//!   cargo build -p weechat-testkit --example ergo

use std::io::Read;

fn main() {
    let server = weechat_testkit::TestErgo::start();
    let info = match &server {
        Some(s) => serde_json::json!({ "port": s.port }),
        None => serde_json::Value::Null,
    };
    println!("{info}");
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    drop(server);
}
