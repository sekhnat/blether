//! A real nginx reverse proxy (podman, `docker.io/library/nginx:alpine`) in front of a test
//! relay under a URL path, as users run WeeChat behind nginx or Caddy. Listens on loopback
//! only (host networking, since rootless podman here has no pasta/tun); removed on drop.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const IMAGE: &str = "docker.io/library/nginx:alpine";

pub struct TestNginx {
    _dir: tempfile::TempDir,
    name: String,
    /// Plain HTTP listener.
    pub port: u16,
    /// TLS listener (self-signed certificate for `localhost`/`127.0.0.1`).
    pub tls_port: u16,
    /// Hex SHA-256 of the TLS certificate (DER), for pinning.
    pub fingerprint: String,
}

impl TestNginx {
    /// Proxy `http(s)://127.0.0.1:<port>/<path>/` to the relay on `127.0.0.1:<relay_port>`.
    /// `None` if podman or openssl is missing, or the image cannot be pulled.
    pub fn start(relay_port: u16, path: &str) -> Option<TestNginx> {
        crate::required("nginx (podman, openssl and the nginx image)", Self::try_start(relay_port, path))
    }

    fn try_start(relay_port: u16, path: &str) -> Option<TestNginx> {
        crate::which("podman")?;
        crate::which("openssl")?;
        let tmp = tempfile::Builder::new().prefix("blether-nginx-").tempdir().ok()?;
        let dir = tmp.path();
        let ok = Command::new("openssl")
            .args(["req", "-x509", "-nodes", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"])
            .args(["-days", "2", "-subj", "/CN=localhost"])
            .args(["-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1"])
            .arg("-keyout")
            .arg(dir.join("key.pem"))
            .arg("-out")
            .arg(dir.join("cert.pem"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return None;
        }
        let fingerprint = cert_fingerprint(&dir.join("cert.pem"))?;
        let (port, tls_port) = (crate::free_port(), crate::free_port());
        let path = path.trim_matches('/');
        let conf = format!(
            "worker_processes 1;\npid /tmp/nginx.pid;\nerror_log /dev/stderr warn;\n\
             events {{ worker_connections 64; }}\n\
             http {{\n  access_log off;\n\
               map $http_upgrade $connection_upgrade {{ default upgrade; '' close; }}\n\
               server {{\n    listen 127.0.0.1:{port};\n    listen 127.0.0.1:{tls_port} ssl;\n\
                 ssl_certificate /etc/blether/cert.pem;\n    ssl_certificate_key /etc/blether/key.pem;\n\
                 location /{path}/ {{\n      proxy_pass http://127.0.0.1:{relay_port}/;\n\
                   proxy_http_version 1.1;\n      proxy_set_header Upgrade $http_upgrade;\n\
                   proxy_set_header Connection $connection_upgrade;\n      proxy_read_timeout 1h;\n    }}\n\
                 location / {{ return 404; }}\n  }}\n}}\n"
        );
        std::fs::write(dir.join("nginx.conf"), conf).ok()?;
        let name = format!("blether-nginx-{port}");
        let mount = format!("{}:/etc/blether:ro,Z", dir.display());
        let started = Command::new("podman")
            .args(["run", "-d", "--rm", "--network", "host", "--name", &name, "-v", &mount, IMAGE])
            .args(["nginx", "-g", "daemon off;", "-c", "/etc/blether/nginx.conf"])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success());
        if !started {
            return None;
        }
        let me = TestNginx { _dir: tmp, name, port, tls_port, fingerprint };
        let deadline = Instant::now() + Duration::from_secs(30);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err()
            || std::net::TcpStream::connect(("127.0.0.1", tls_port)).is_err()
        {
            if Instant::now() > deadline {
                eprintln!("nginx did not start:\n{}", me.log());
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

impl Drop for TestNginx {
    fn drop(&mut self) {
        let _ = Command::new("podman")
            .args(["rm", "-f", "-t", "0", &self.name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Hex SHA-256 of a PEM certificate's DER encoding, via openssl.
fn cert_fingerprint(pem: &Path) -> Option<String> {
    let out = Command::new("openssl").args(["x509", "-noout", "-fingerprint", "-sha256", "-in"]).arg(pem).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    Some(text.trim().rsplit_once('=')?.1.replace(':', "").to_ascii_lowercase())
}
