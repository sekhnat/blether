//! A real Up1 server for the e2e suites: prints `{"url": …, "api_key": …}` (or `null` when
//! podman or the image is unavailable) and runs until stdin closes.
//!
//!   cargo build -p weechat-testkit --example up1

use std::io::Read;

fn main() {
    let server = weechat_testkit::TestUp1::start();
    let info = match &server {
        Some(s) => serde_json::json!({ "url": s.url, "api_key": s.api_key }),
        None => serde_json::Value::Null,
    };
    println!("{info}");
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    drop(server);
}
