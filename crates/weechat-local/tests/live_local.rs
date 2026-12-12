//! Real-system tests: provision a managed WeeChat, run it under systemd --user, connect
//! over its UNIX socket; and an SSH tunnel to localhost when key auth is available.

use std::time::Duration;

use weechat_api::{Colors, Connection, Credentials, Endpoint, HashAlgo, http};
use weechat_local::headless::{self, Managed};
use weechat_local::ssh::{RemoteTarget, Tunnel, TunnelConfig};
use weechat_testkit as tk;

fn systemd_user_available() -> bool {
    std::process::Command::new("systemctl").args(["--user", "is-system-running"]).output().is_ok_and(|o| {
        let s = String::from_utf8_lossy(&o.stdout);
        s.contains("running") || s.contains("degraded")
    })
}

struct StopOnDrop(Managed);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", &format!("{}.service", self.0.unit)])
            .stderr(std::process::Stdio::null())
            .status();
    }
}

async fn connect_unix(path: std::path::PathBuf, password: &str) -> Connection {
    let ep = Endpoint::Unix { path };
    let params = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    let (conn, _rx) = Connection::connect(&ep, &params, &Credentials::new(password)).await.unwrap();
    conn
}

#[tokio::test(flavor = "multi_thread")]
async fn provision_and_run_managed_instance_under_systemd() {
    if !tk::require("weechat-headless and a systemd user session", headless::installed_version().await.is_some() && systemd_user_available()) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let unit = format!("blether-test-{}-{}", std::process::id(), rand_suffix());
    let m = Managed::new(dir.path().join("weechat"), unit);
    assert!(!m.is_provisioned());
    let password = "p\"w\\ with spaces and ${sec} chars";
    m.provision(password).await.unwrap();
    assert!(m.is_provisioned());
    let relay_conf = std::fs::read_to_string(m.dir.join("relay.conf")).unwrap();
    assert!(!relay_conf.contains("with spaces"), "password must not be stored in relay.conf");
    assert!(relay_conf.contains("${sec.data.relay}"));

    m.start_transient().await.unwrap();
    let _guard = StopOnDrop(m.clone());
    m.wait_ready(Duration::from_secs(15)).await.unwrap();
    assert!(m.is_active().await);

    let conn = connect_unix(m.socket_path(), password).await;
    let buffers = conn.buffers(0, false, Colors::Strip).await.unwrap();
    assert!(buffers.iter().any(|b| b.name == "core.weechat"));

    // Wrong password is rejected.
    let ep = Endpoint::Unix { path: m.socket_path() };
    let params = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    assert!(Connection::connect(&ep, &params, &Credentials::new("wrong")).await.is_err());

    // Socket is private to the user.
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(m.socket_path()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode & 0o077, 0, "socket mode {mode:o}");

    m.stop().await.unwrap();
    assert!(!m.is_active().await);
}

fn tunnel_config(sshd: &tk::TestSshd, remote: RemoteTarget, local: std::path::PathBuf) -> TunnelConfig {
    TunnelConfig {
        destination: sshd.destination(),
        port: Some(sshd.port),
        remote,
        local_socket: local,
        options: sshd.client_options(),
        askpass: None,
    }
}

/// Real `ssh -L` through a private sshd to a real WeeChat's UNIX-socket relay.
#[tokio::test(flavor = "multi_thread")]
async fn ssh_tunnel_to_remote_unix_socket() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("SKIP: needs weechat-headless and OpenSSH (sshd + ssh)");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let cfg = tunnel_config(&sshd, RemoteTarget::Unix(wc.socket.display().to_string()), dir.path().join("t.sock"));
    let mut tunnel = Tunnel::open(&cfg).await.unwrap_or_else(|e| panic!("{e}\nsshd log:\n{}", sshd.log()));
    // Forwarded socket is private to the user (StreamLocalBindMask=0177).
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&tunnel.local_socket).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode & 0o077, 0, "tunnel socket mode {mode:o}");

    let conn = connect_unix(tunnel.local_socket.clone(), tk::PASSWORD).await;
    let buffers = conn.buffers(0, false, Colors::Strip).await.unwrap();
    assert!(buffers.iter().any(|b| b.name == "core.weechat"));
    assert!(tunnel.is_alive());
    assert!(sshd.log().contains("Accepted publickey"), "{}", sshd.log());

    // The tunnel going away is noticed (ssh exits when the server drops).
    drop(sshd);
    let err = tokio::time::timeout(Duration::from_secs(15), tunnel.wait_exit()).await.expect("ssh should exit");
    assert!(!tunnel.is_alive(), "{err}");
    let _ = conn;
}

/// Tunnel to a relay TCP port on the SSH host's localhost.
#[tokio::test(flavor = "multi_thread")]
async fn ssh_tunnel_to_remote_tcp_port() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("SKIP: needs weechat-headless and OpenSSH (sshd + ssh)");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let remote = RemoteTarget::Tcp { host: "127.0.0.1".into(), port: wc.port };
    let tunnel = Tunnel::open(&tunnel_config(&sshd, remote, dir.path().join("t.sock"))).await.unwrap();
    let conn = connect_unix(tunnel.local_socket.clone(), tk::PASSWORD).await;
    assert!(!conn.version().await.unwrap().weechat_version.is_empty());
    tunnel.close().await;
}

/// A changed host key must be refused (no silent MITM), with ssh's message reported.
#[tokio::test(flavor = "multi_thread")]
async fn ssh_tunnel_refuses_unknown_host_key() {
    let Some(sshd) = tk::TestSshd::start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = tunnel_config(&sshd, RemoteTarget::Tcp { host: "127.0.0.1".into(), port: 1 }, dir.path().join("t.sock"));
    let empty = dir.path().join("empty_known_hosts");
    std::fs::write(&empty, "").unwrap();
    for o in &mut cfg.options {
        if o.starts_with("UserKnownHostsFile=") {
            *o = format!("UserKnownHostsFile={}", empty.display());
        }
    }
    let err = Tunnel::open(&cfg).await.err().expect("must fail").to_string();
    assert!(err.contains("Host key verification failed"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ssh_tunnel_reports_failures() {
    if !tk::require("ssh", headless::which("ssh").is_some()) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let cfg = TunnelConfig {
        destination: "nonexistent-host.invalid".into(),
        port: None,
        remote: RemoteTarget::Tcp { host: "localhost".into(), port: 9000 },
        local_socket: dir.path().join("t.sock"),
        options: vec!["ConnectTimeout=3".into()],
        askpass: None,
    };
    let err = Tunnel::open(&cfg).await.err().expect("must fail");
    assert!(err.to_string().contains("ssh exited"), "{err}");
}

fn rand_suffix() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()
}
