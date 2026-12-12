//! A real Up1 server (the encrypted file sharing share.riseup.net runs), for upload tests
//! without the internet. Up1's Node server at a pinned commit runs in podman, on loopback
//! only (host networking), with fresh random API and delete keys; removed on drop.
//!
//! The image is built once (it needs the network then: node image, git clone, npm install)
//! and reused offline afterwards.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Upload/Up1 commit the image is built from.
pub const COMMIT: &str = "15f9c11155836c156d85ddf150f3a3147fb9674d";
pub const IMAGE: &str = "localhost/blether-up1:15f9c11";

const CONTAINERFILE: &str = r#"FROM docker.io/library/node:22-alpine
RUN apk add --no-cache git \
 && git clone https://github.com/Upload/Up1 /up1 \
 && cd /up1 && git checkout COMMIT \
 && cd server && npm install --omit=dev --no-audit --no-fund \
 && mkdir -p /up1/i
WORKDIR /up1/server
CMD ["node", "server.js"]
"#;

/// Largest file the test server accepts (share.riseup.net's limit).
pub const MAX_FILE_SIZE: u64 = 50_000_000;

pub struct TestUp1 {
    _dir: tempfile::TempDir,
    name: String,
    pub port: u16,
    /// Base URL, ending in `/`.
    pub url: String,
    pub api_key: String,
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut buf)).expect("/dev/urandom");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Build the image unless it exists. `false` if that fails (e.g. offline on first use).
fn ensure_image() -> bool {
    let exists = Command::new("podman").args(["image", "exists", IMAGE]).status().is_ok_and(|s| s.success());
    if exists {
        return true;
    }
    eprintln!("building {IMAGE} (once)…");
    // An empty build context (podman cannot overlay /tmp itself).
    let Ok(context) = tempfile::Builder::new().prefix("blether-up1-build-").tempdir() else { return false };
    let Ok(mut child) = Command::new("podman")
        .args(["build", "-q", "--network", "host", "-t", IMAGE, "-f", "-", "."])
        .current_dir(context.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
    else {
        return false;
    };
    let file = CONTAINERFILE.replace("COMMIT", COMMIT);
    let _ = child.stdin.take().unwrap().write_all(file.as_bytes());
    child.wait().is_ok_and(|s| s.success())
}

impl TestUp1 {
    /// `None` if podman is missing or the image cannot be built.
    pub fn start() -> Option<TestUp1> {
        crate::required("the Up1 server (podman and its image)", Self::try_start())
    }

    fn try_start() -> Option<TestUp1> {
        crate::which("podman")?;
        if !ensure_image() {
            return None;
        }
        let tmp = tempfile::Builder::new().prefix("blether-up1-").tempdir().ok()?;
        let port = crate::free_port();
        let api_key = random_hex(16);
        let conf = serde_json::json!({
            "api_key": api_key,
            "delete_key": random_hex(16),
            "maximum_file_size": MAX_FILE_SIZE,
            "path": { "i": "../i", "client": "../client" },
            "http": { "enabled": true, "listen": format!("127.0.0.1:{port}") },
            "https": { "enabled": false, "listen": ":443", "cert": "./cert.pem", "key": "./key.pem" },
            "cloudflare-cache-invalidate": { "enabled": false, "token": "", "email": "", "domain": "" }
        });
        std::fs::write(tmp.path().join("server.conf"), conf.to_string()).ok()?;
        let name = format!("blether-up1-{port}");
        let mount = format!("{}:/up1/server/server.conf:ro,Z", tmp.path().join("server.conf").display());
        let started = Command::new("podman")
            .args(["run", "-d", "--rm", "--network", "host", "--name", &name, "-v", &mount, IMAGE])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success());
        if !started {
            return None;
        }
        let me = TestUp1 { _dir: tmp, name, port, url: format!("http://127.0.0.1:{port}/"), api_key };
        let deadline = Instant::now() + Duration::from_secs(30);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            if Instant::now() > deadline {
                eprintln!("Up1 did not start:\n{}", me.log());
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Some(me)
    }

    /// Files the server has stored (uploads, including failed ones' temporary files).
    pub fn stored_files(&self) -> usize {
        Command::new("podman")
            .args(["exec", &self.name, "ls", "-A", "/up1/i"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.is_empty()).count())
            .unwrap_or(0)
    }

    pub fn log(&self) -> String {
        Command::new("podman")
            .args(["logs", &self.name])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
            .unwrap_or_default()
    }
}

impl Drop for TestUp1 {
    fn drop(&mut self) {
        let _ = Command::new("podman")
            .args(["rm", "-f", "-t", "0", &self.name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
