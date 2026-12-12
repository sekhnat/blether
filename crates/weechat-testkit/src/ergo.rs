//! A real IRC server (ergo, the one `scripts/dev-relay.sh` runs) for tests that need IRC: in
//! podman, on loopback only (host networking), with its plain and TLS listeners on free ports,
//! throttling and fake lag off; removed on drop.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const IMAGE: &str = "ghcr.io/ergochat/ergo:stable";

pub struct TestErgo {
    _dir: tempfile::TempDir,
    name: String,
    /// Plain-text IRC port on 127.0.0.1.
    pub port: u16,
}

/// ergo's default configuration, patched: loopback listeners on the given ports, no
/// connection throttling, no fake lag.
fn config(default: &str, port: u16, tls_port: u16) -> String {
    let mut c = default
        .replace("path: languages", "path: /ircd-bin/languages")
        .replace("        \":6667\":", &format!("        \"127.0.0.1:{port}\":"))
        .replace("        \":6697\":", &format!("        \"127.0.0.1:{tls_port}\":"))
        .replace("throttle: true", "throttle: false");
    if let Some(at) = c.find("\nfakelag:")
        && let Some(rel) = c[at..].find("enabled: true")
    {
        c.replace_range(at + rel..at + rel + "enabled: true".len(), "enabled: false");
    }
    c
}

impl TestErgo {
    /// `None` without podman or the image (pulled when missing, which needs the network).
    pub fn start() -> Option<TestErgo> {
        crate::required("the ergo IRC server (podman and its image)", Self::try_start())
    }

    fn try_start() -> Option<TestErgo> {
        crate::which("podman")?;
        let have = Command::new("podman").args(["image", "exists", IMAGE]).status().is_ok_and(|s| s.success());
        if !have && !Command::new("podman").args(["pull", "-q", IMAGE]).stdout(Stdio::null()).status().is_ok_and(|s| s.success()) {
            return None;
        }
        let default = Command::new("podman")
            .args(["run", "--rm", "--network", "none", "--entrypoint", "cat", IMAGE, "/ircd-bin/default.yaml"])
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        let (port, tls_port) = (crate::free_port(), crate::free_port());
        let dir = tempfile::Builder::new().prefix("blether-ergo-").tempdir().ok()?;
        let conf = dir.path().join("ircd.yaml");
        std::fs::write(&conf, config(&String::from_utf8_lossy(&default.stdout), port, tls_port)).ok()?;
        let name = format!("blether-ergo-{port}");
        let mount = format!("{}:/ircd/ircd.yaml:ro,Z", conf.display());
        let started = Command::new("podman")
            .args(["run", "-d", "--rm", "--network", "host", "--name", &name, "-v", &mount, IMAGE])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success());
        if !started {
            return None;
        }
        let me = TestErgo { _dir: dir, name, port };
        let deadline = Instant::now() + Duration::from_secs(30);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            if Instant::now() > deadline {
                eprintln!("ergo did not start:\n{}", me.log());
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Some(me)
    }

    pub fn log(&self) -> String {
        Command::new("podman")
            .args(["logs", &self.name])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
            .unwrap_or_default()
    }
}

impl Drop for TestErgo {
    fn drop(&mut self) {
        let _ = Command::new("podman").args(["rm", "-f", "-t", "0", &self.name]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn config_is_patched() {
        let default = "languages:\n    path: languages\nserver:\n    listeners:\n        \":6667\":\n        \":6697\":\n            tls:\n    ip-limits:\n        throttle: true\nfakelag:\n    window: 1s\n    enabled: true\nother:\n    enabled: true\n";
        let c = super::config(default, 1234, 5678);
        assert!(c.contains("\"127.0.0.1:1234\":") && c.contains("\"127.0.0.1:5678\":"));
        assert!(c.contains("throttle: false") && c.contains("path: /ircd-bin/languages"));
        assert!(c.contains("fakelag:\n    window: 1s\n    enabled: false\nother:\n    enabled: true"));
    }
}
