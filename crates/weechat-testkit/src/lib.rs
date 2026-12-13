//! Throwaway `weechat-headless` instances for integration tests.
//!
//! Each [`TestWeechat`] gets its own temporary `--dir`, a free TCP port with an `api`
//! relay, a UNIX-socket `api` relay, and optionally a TLS relay with a self-signed
//! certificate. The process is killed when the value is dropped, so tests can run in
//! parallel against real WeeChat.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::Value;

mod sshd;
pub use sshd::TestSshd;
mod nginx;
pub use nginx::TestNginx;
mod up1;
pub use up1::TestUp1;
mod ergo;
pub use ergo::TestErgo;
mod proxy;
pub use proxy::{TestHttpProxy, TestSocks};

pub const PASSWORD: &str = "testkit-password";

/// Find an executable in `$PATH`.
pub fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// With `BLETHER_TEST_REQUIRE_TOOLS=1` (set in CI), a test that would skip itself for a
/// missing tool fails instead, naming the tool.
pub fn tools_required() -> bool {
    std::env::var_os("BLETHER_TEST_REQUIRE_TOOLS").is_some_and(|v| v == "1")
}

/// `found`, or, when it is false: a panic naming `what` if tools are required
/// ([`tools_required`]), else a SKIP line on stderr.
pub fn require(what: &str, found: bool) -> bool {
    if !found {
        assert!(!tools_required(), "{what} is required (BLETHER_TEST_REQUIRE_TOOLS=1) but unavailable");
        eprintln!("SKIP: {what} unavailable");
    }
    found
}

/// [`require`] for a service a test starts: `None` means it could not be started.
pub(crate) fn required<T>(what: &str, started: Option<T>) -> Option<T> {
    require(what, started.is_some());
    started
}

/// Is `weechat-headless` available? Integration tests skip themselves when it is not.
pub fn available() -> bool {
    Command::new("weechat-headless").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
}

/// Start a default instance, or return `None` (and print why) if WeeChat is unavailable.
pub fn start() -> Option<TestWeechat> {
    Builder::default().start()
}

/// Path of a bundled WeeChat script fixture (e.g. `nicklist.py`).
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

#[derive(Debug, Clone, Default)]
pub struct Builder {
    tls: bool,
    totp_secret: Option<String>,
    commands: Vec<String>,
    scripts: Vec<PathBuf>,
}

impl Builder {
    /// Also listen with a TLS api relay (self-signed certificate for `localhost`).
    pub fn tls(mut self) -> Self {
        self.tls = true;
        self
    }
    pub fn totp_secret(mut self, secret: &str) -> Self {
        self.totp_secret = Some(secret.to_owned());
        self
    }
    /// Extra WeeChat command run at startup (must not contain `;`).
    pub fn command(mut self, cmd: impl Into<String>) -> Self {
        self.commands.push(cmd.into());
        self
    }
    /// Load a Python script fixture at startup.
    pub fn script(mut self, name: &str) -> Self {
        self.scripts.push(fixture(name));
        self
    }

    pub fn start(self) -> Option<TestWeechat> {
        if !require("weechat-headless", available()) {
            return None;
        }
        Some(TestWeechat::spawn(self))
    }
}

pub struct TestWeechat {
    child: Child,
    dir: tempfile::TempDir,
    pub port: u16,
    pub tls_port: Option<u16>,
    pub socket: PathBuf,
    totp_secret: Option<String>,
}

/// RFC 6238 TOTP (HMAC-SHA1, 30 s, 6 digits) for a base32 secret, as WeeChat expects.
pub fn totp_now(secret_b32: &str) -> String {
    use hmac::{Hmac, Mac};
    let key = data_encoding::BASE32_NOPAD.decode(secret_b32.trim_end_matches('=').to_ascii_uppercase().as_bytes()).expect("base32 secret");
    let step = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 30;
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(&key).unwrap();
    mac.update(&step.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let off = (h[19] & 0xf) as usize;
    let code = u32::from_be_bytes([h[off] & 0x7f, h[off + 1], h[off + 2], h[off + 3]]) % 1_000_000;
    format!("{code:06}")
}

pub(crate) fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

impl TestWeechat {
    fn spawn(b: Builder) -> TestWeechat {
        let dir = tempfile::Builder::new().prefix("weechat-testkit-").tempdir().unwrap();
        let port = free_port();
        let socket = dir.path().join("api.sock");
        let mut cmds = vec![
            format!("/set relay.network.password {PASSWORD}"),
            // Keep PBKDF2 cheap in tests.
            "/set relay.network.password_hash_iterations 1000".to_owned(),
            "/set relay.network.max_clients 0".to_owned(),
            format!("/relay add ipv4.api {port}"),
            format!("/relay add unix.api {}", socket.display()),
        ];
        let mut tls_port = None;
        if b.tls {
            let pem = dir.path().join("relay.pem");
            let status = Command::new("openssl")
                .args(["req", "-x509", "-nodes", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"])
                .args(["-days", "2", "-subj", "/CN=localhost"])
                .args(["-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1"])
                .arg("-keyout")
                .arg(&pem)
                .arg("-out")
                .arg(dir.path().join("cert.pem"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .expect("openssl is required for TLS tests");
            assert!(status.success(), "openssl failed");
            // WeeChat wants key and certificate in one file.
            let mut combined = std::fs::read(&pem).unwrap();
            combined.extend(std::fs::read(dir.path().join("cert.pem")).unwrap());
            std::fs::write(&pem, combined).unwrap();
            let p = free_port();
            cmds.push(format!("/set relay.network.tls_cert_key {}", pem.display()));
            cmds.push("/relay tlscertkey".to_owned());
            cmds.push(format!("/relay add ipv4.tls.api {p}"));
            tls_port = Some(p);
        }
        if let Some(secret) = &b.totp_secret {
            cmds.push(format!("/set relay.network.totp_secret {secret}"));
        }
        for s in &b.scripts {
            cmds.push(format!("/python load {}", s.display()));
        }
        cmds.extend(b.commands);
        for c in &cmds {
            assert!(!c.contains(';'), "startup command must not contain ';': {c}");
        }
        let log = std::fs::File::create(dir.path().join("headless.log")).unwrap();
        let child = Command::new("weechat-headless")
            // Secured data is decrypted only when a test says so.
            .env_remove("WEECHAT_PASSPHRASE")
            .arg("--dir")
            .arg(dir.path())
            .arg("-r")
            .arg(cmds.join(";"))
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("cannot spawn weechat-headless");
        let wc = TestWeechat { child, dir, port, tls_port, socket, totp_secret: b.totp_secret.clone() };
        wc.wait_ready();
        wc
    }

    fn wait_ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            // The handshake needs no authentication (works with TOTP enabled too).
            let hs = serde_json::json!({ "password_hash_algo": ["plain"] });
            if let Ok((200, _)) = self.http("POST", "/api/handshake", Some(&hs))
                && self.socket.exists()
                && self.tls_port.is_none_or(|p| TcpStream::connect(("127.0.0.1", p)).is_ok())
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("weechat-headless did not become ready; log:\n{}", self.log());
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }
    pub fn password(&self) -> &str {
        PASSWORD
    }
    /// `http://127.0.0.1:<port>`
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    pub fn tls_url(&self) -> Option<String> {
        self.tls_port.map(|p| format!("https://localhost:{p}"))
    }
    /// PID of the weechat-headless process (unchanged by `/upgrade`, which re-executes in place).
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Plain text of the last `n` lines of the core buffer.
    pub fn core_text(&self, n: u32) -> String {
        let lines = self.get(&format!("/api/buffers/core.weechat/lines?lines=-{n}&colors=strip"));
        lines.as_array().into_iter().flatten().filter_map(|l| l["message"].as_str()).collect::<Vec<_>>().join("\n")
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("headless.log")).unwrap_or_default()
    }

    /// Blocking authenticated HTTP request (plain password) over the TCP relay.
    pub fn http(&self, method: &str, path: &str, body: Option<&Value>) -> std::io::Result<(u16, Value)> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port))?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        let auth = base64::engine::general_purpose::STANDARD.encode(format!("plain:{PASSWORD}"));
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let totp = self.totp_secret.as_deref().map(|t| format!("x-weechat-totp: {}\r\n", totp_now(t))).unwrap_or_default();
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAuthorization: Basic {auth}\r\n{totp}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        // WeeChat keeps the socket open despite "Connection: close": honour Content-Length.
        let mut raw = Vec::new();
        let mut chunk = [0u8; 8192];
        let (head_len, content_length) = loop {
            let n = s.read(&mut chunk)?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "closed before headers"));
            }
            raw.extend_from_slice(&chunk[..n]);
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                let len = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                break (pos + 4, len);
            }
        };
        while raw.len() < head_len + content_length {
            let n = s.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
        }
        let head = String::from_utf8_lossy(&raw[..head_len]);
        let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let payload = &raw[head_len..(head_len + content_length).min(raw.len())];
        let json = serde_json::from_slice(payload).unwrap_or(Value::Null);
        Ok((status, json))
    }

    /// Run a command (or send text) on a buffer, by full name. Panics if rejected.
    pub fn input(&self, buffer: &str, command: &str) {
        let body = serde_json::json!({ "buffer_name": buffer, "command": command });
        let (status, resp) = self.http("POST", "/api/input", Some(&body)).expect("input request failed");
        assert_eq!(status, 204, "input {command:?} on {buffer} → {status} {resp}");
    }

    /// Run a command on the core buffer.
    pub fn command(&self, command: &str) {
        self.input("core.weechat", command);
    }

    /// GET a JSON resource.
    pub fn get(&self, path: &str) -> Value {
        let (status, v) = self.http("GET", path, None).expect("GET failed");
        assert_eq!(status, 200, "GET {path} → {status} {v}");
        v
    }

    /// Keep `secret` in WeeChat's secured data, encrypted with `passphrase`, and restart:
    /// WeeChat starts without the passphrase, so the data stays encrypted (as after any
    /// restart of `weechat-headless`), until `/secure decrypt`.
    pub fn lock_secured_data(&mut self, passphrase: &str, secret: &str) {
        self.command(&format!("/secure passphrase {passphrase}"));
        self.command(&format!("/secure set testkit {secret}"));
        self.command("/save sec");
        let sec = self.dir.path().join("sec.conf");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !std::fs::read_to_string(&sec).is_ok_and(|s| s.contains("__passphrase__ = on") && s.contains("testkit")) {
            assert!(Instant::now() < deadline, "sec.conf was not saved encrypted");
            std::thread::sleep(Duration::from_millis(50));
        }
        self.restart();
    }

    /// Kill the process (e.g. to test reconnection); the directory is kept.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Restart after [`TestWeechat::kill`] with the same directory, port and socket.
    pub fn restart(&mut self) {
        self.kill();
        let _ = std::fs::remove_file(&self.socket);
        let log = std::fs::OpenOptions::new().append(true).open(self.dir.path().join("headless.log")).unwrap();
        // Configuration (relay ports, password) was saved on exit? Not on kill: re-add.
        let cmds = [
            format!("/set relay.network.password {PASSWORD}"),
            "/set relay.network.password_hash_iterations 1000".to_owned(),
            format!("/relay addreplace ipv4.api {}", self.port),
            format!("/relay addreplace unix.api {}", self.socket.display()),
        ];
        self.child = Command::new("weechat-headless")
            .env_remove("WEECHAT_PASSPHRASE")
            .arg("--dir")
            .arg(self.dir.path())
            .arg("-r")
            .arg(cmds.join(";"))
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("cannot respawn weechat-headless");
        self.wait_ready();
    }
}

impl Drop for TestWeechat {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
