//! Real proxies on loopback for G23's tests:
//!
//! - [`TestSocks`]: OpenSSH's dynamic forwarding (`ssh -N -D`) through a [`TestSshd`]: a
//!   SOCKS5 server that resolves names itself too (`socks5h`).
//! - [`TestHttpProxy`]: tinyproxy (podman, an image built from Alpine once) answering
//!   `CONNECT`, with its log to see what went through it.

use std::io::Write as _;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::TestSshd;

pub struct TestSocks {
    child: Child,
    _sshd: TestSshd,
    pub port: u16,
}

impl TestSocks {
    /// `None` without OpenSSH.
    pub fn start() -> Option<TestSocks> {
        crate::required("the SOCKS proxy (OpenSSH)", Self::try_start())
    }

    fn try_start() -> Option<TestSocks> {
        let sshd = TestSshd::start()?;
        let port = crate::free_port();
        let mut cmd = Command::new("ssh");
        cmd.args(["-N", "-D", &format!("127.0.0.1:{port}"), "-p", &sshd.port.to_string(), "-o", "BatchMode=yes"]);
        for o in sshd.client_options() {
            cmd.args(["-o", &o]);
        }
        let child = cmd.arg(sshd.destination()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::inherit()).spawn().ok()?;
        let mut me = TestSocks { child, _sshd: sshd, port };
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            if Instant::now() > deadline || me.child.try_wait().ok().flatten().is_some() {
                eprintln!("ssh -D did not start");
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(me)
    }

    pub fn url(&self, kind: &str) -> String {
        format!("{kind}://127.0.0.1:{}", self.port)
    }
}

impl Drop for TestSocks {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub const TINYPROXY_IMAGE: &str = "localhost/blether-tinyproxy:1";

const CONTAINERFILE: &str = "FROM docker.io/library/alpine:3.22\nRUN apk add --no-cache tinyproxy\n";

/// Build the image unless it exists. `false` if that fails (e.g. offline on first use).
fn ensure_image() -> bool {
    let exists = Command::new("podman").args(["image", "exists", TINYPROXY_IMAGE]).status().is_ok_and(|s| s.success());
    if exists {
        return true;
    }
    eprintln!("building {TINYPROXY_IMAGE} (once)…");
    let Ok(context) = tempfile::Builder::new().prefix("blether-tinyproxy-build-").tempdir() else { return false };
    let Ok(mut child) = Command::new("podman")
        .args(["build", "-q", "--network", "host", "-t", TINYPROXY_IMAGE, "-f", "-", "."])
        .current_dir(context.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
    else {
        return false;
    };
    let _ = child.stdin.take().unwrap().write_all(CONTAINERFILE.as_bytes());
    child.wait().is_ok_and(|s| s.success())
}

pub struct TestHttpProxy {
    _dir: tempfile::TempDir,
    name: String,
    pub port: u16,
}

impl TestHttpProxy {
    /// `None` if podman is missing or the image cannot be built.
    pub fn start() -> Option<TestHttpProxy> {
        crate::required("the HTTP proxy (podman and its image)", Self::try_start())
    }

    fn try_start() -> Option<TestHttpProxy> {
        crate::which("podman")?;
        if !ensure_image() {
            return None;
        }
        let tmp = tempfile::Builder::new().prefix("blether-tinyproxy-").tempdir().ok()?;
        let port = crate::free_port();
        // Loopback only; CONNECT to any port (the relay's is not 443); log every connection.
        let conf = format!(
            "Port {port}\nListen 127.0.0.1\nTimeout 600\nLogLevel Connect\nMaxClients 20\nAllow 127.0.0.1\n\
             DisableViaHeader Yes\n"
        );
        std::fs::write(tmp.path().join("tinyproxy.conf"), conf).ok()?;
        let name = format!("blether-tinyproxy-{port}");
        let mount = format!("{}:/etc/blether:ro,Z", tmp.path().display());
        let started = Command::new("podman")
            .args(["run", "-d", "--rm", "--network", "host", "--name", &name, "-v", &mount, TINYPROXY_IMAGE])
            .args(["tinyproxy", "-d", "-c", "/etc/blether/tinyproxy.conf"])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success());
        if !started {
            return None;
        }
        let me = TestHttpProxy { _dir: tmp, name, port };
        let deadline = Instant::now() + Duration::from_secs(30);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            if Instant::now() > deadline {
                eprintln!("tinyproxy did not start:\n{}", me.log());
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Some(me)
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// What tinyproxy logged (each `CONNECT` names its target).
    pub fn log(&self) -> String {
        Command::new("podman")
            .args(["logs", &self.name])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
            .unwrap_or_default()
    }
}

impl Drop for TestHttpProxy {
    fn drop(&mut self) {
        let _ = Command::new("podman")
            .args(["rm", "-f", "-t", "0", &self.name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
