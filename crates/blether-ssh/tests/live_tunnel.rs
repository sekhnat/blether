//! The Rust SSH tunnel through a real, private sshd to a real WeeChat (weechat-testkit).
//! Skipped where weechat-headless or OpenSSH's sshd is not installed.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_ssh::{Config, Error, Tunnel};
use weechat_api::{Colors, Connection, Credentials, Endpoint, HashAlgo, http};
use weechat_local::ssh::RemoteTarget;
use weechat_local::ssh::askpass::{Handler, Prompt, PromptKind};
use weechat_testkit as tk;

fn user() -> String {
    std::env::var("USER").unwrap_or_else(|_| "root".into())
}

fn config(sshd: &tk::TestSshd, remote: RemoteTarget, dir: &tempfile::TempDir) -> Config {
    Config {
        host: "127.0.0.1".into(),
        port: sshd.port,
        user: user(),
        host_key: Some(sshd.host_key_fingerprint()),
        key: Some(sshd.client_key()),
        remote,
        local_socket: dir.path().join("tunnel").join("t.sock"),
        prompts: None,
    }
}

async fn connect_unix(path: std::path::PathBuf) -> Connection {
    let ep = Endpoint::Unix { path };
    let params = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    let (conn, _rx) = Connection::connect(&ep, &params, &Credentials::new(tk::PASSWORD)).await.unwrap();
    conn
}

/// Answers prompts from a list, recording what was asked.
fn answers(list: Vec<&'static str>) -> (Handler, Arc<Mutex<Vec<Prompt>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let queue = Arc::new(Mutex::new(list.into_iter().map(str::to_owned).collect::<std::collections::VecDeque<_>>()));
    let log = asked.clone();
    let handler: Handler = Arc::new(move |p: Prompt| {
        log.lock().unwrap().push(p);
        let a = queue.lock().unwrap().pop_front();
        Box::pin(async move { a })
    });
    (handler, asked)
}

const SKIP: &str = "SKIP: needs weechat-headless and OpenSSH (sshd)";

#[tokio::test(flavor = "multi_thread")]
async fn tunnel_to_remote_unix_socket() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&sshd, RemoteTarget::Unix(wc.socket.display().to_string()), &dir);
    let mut tunnel = Tunnel::open(&cfg).await.unwrap_or_else(|e| panic!("{e}\nsshd log:\n{}", sshd.log()));
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&tunnel.local_socket).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode & 0o077, 0, "tunnel socket mode {mode:o}");

    // Two relay connections through one session (the REST handshake, then the WebSocket).
    let conn = connect_unix(tunnel.local_socket.clone()).await;
    let buffers = conn.buffers(0, false, Colors::Strip).await.unwrap();
    assert!(buffers.iter().any(|b| b.name == "core.weechat"));
    assert!(tunnel.is_alive());
    assert!(sshd.log().contains("Accepted publickey"), "{}", sshd.log());

    // The server going away is noticed.
    drop(sshd);
    let asked = std::time::Instant::now();
    tokio::time::timeout(Duration::from_secs(90), tunnel.wait_exit()).await.expect("the tunnel should end");
    // Told by the session, not found by a keepalive or a poll.
    assert!(asked.elapsed() < Duration::from_secs(2), "noticed after {:?}", asked.elapsed());
    assert!(!tunnel.is_alive());
    drop(conn);
}

#[tokio::test(flavor = "multi_thread")]
async fn tunnel_to_remote_tcp_port() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&sshd, RemoteTarget::Tcp { host: "127.0.0.1".into(), port: wc.port }, &dir);
    let tunnel = Tunnel::open(&cfg).await.unwrap();
    let conn = connect_unix(tunnel.local_socket.clone()).await;
    assert!(!conn.version().await.unwrap().weechat_version.is_empty());
    tunnel.close().await;
}

/// No fingerprint yet: refused, with the server's fingerprint for the user to confirm; a
/// different one: refused as changed.
#[tokio::test(flavor = "multi_thread")]
async fn host_keys_are_checked() {
    let Some(sshd) = tk::TestSshd::start() else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(&sshd, RemoteTarget::Tcp { host: "127.0.0.1".into(), port: 1 }, &dir);
    cfg.host_key = None;
    match Tunnel::open(&cfg).await {
        Err(Error::UnknownHostKey(fp)) => assert!(blether_ssh::same_fingerprint(&fp, &sshd.host_key_fingerprint()), "{fp}"),
        other => panic!("expected an unknown host key, got {:?}", other.err()),
    }
    cfg.host_key = Some("SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into());
    assert!(matches!(Tunnel::open(&cfg).await, Err(Error::HostKeyChanged { .. })));
    assert!(!sshd.log().contains("Accepted"), "nothing may sign in to an unchecked server");
}

/// A passphrase-protected key: the passphrase is asked for, again after a wrong one.
#[tokio::test(flavor = "multi_thread")]
async fn key_passphrase_is_asked_for() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start_with_passphrase("correct horse")) else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(&sshd, RemoteTarget::Unix(wc.socket.display().to_string()), &dir);
    let (handler, asked) = answers(vec!["wrong", "correct horse"]);
    cfg.prompts = Some(handler);
    let tunnel = Tunnel::open(&cfg).await.unwrap_or_else(|e| panic!("{e}"));
    {
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert!(asked.iter().all(|p| matches!(p.kind, PromptKind::Passphrase { .. })));
    }
    drop(tunnel);

    // Cancelling the question ends the attempt.
    let (handler, _) = answers(vec![]);
    cfg.prompts = Some(handler);
    assert!(matches!(Tunnel::open(&cfg).await, Err(Error::Cancelled)));
}

/// A key generated by Blether signs in once the server has its public line.
#[tokio::test(flavor = "multi_thread")]
async fn generated_key_signs_in() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (private, public) = blether_ssh::generate_key("blether@test").unwrap();
    let mut cfg = config(&sshd, RemoteTarget::Unix(wc.socket.display().to_string()), &dir);
    cfg.key = Some(private);
    assert!(matches!(Tunnel::open(&cfg).await, Err(Error::KeyRefused(_))), "not authorized yet");
    sshd.authorize(&public);
    let tunnel = Tunnel::open(&cfg).await.unwrap_or_else(|e| panic!("{e}\n{}", sshd.log()));
    let conn = connect_unix(tunnel.local_socket.clone()).await;
    assert!(!conn.version().await.unwrap().weechat_version.is_empty());
}

/// A server that takes only keys (the test sshd, as many do) is not asked for a password it
/// would never accept: an unknown key, or none, is reported as such, without a prompt.
#[tokio::test(flavor = "multi_thread")]
async fn key_only_server_is_not_asked_for_a_password() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (private, _) = blether_ssh::generate_key("blether@test").unwrap();
    let mut cfg = config(&sshd, RemoteTarget::Unix(wc.socket.display().to_string()), &dir);
    let (handler, asked) = answers(vec!["password", "password", "password"]);
    cfg.prompts = Some(handler);

    cfg.key = Some(private);
    let refused = Tunnel::open(&cfg).await;
    assert!(matches!(refused, Err(Error::KeyRefused(_))), "{:?}", refused.err());
    cfg.key = None;
    let no_key = Tunnel::open(&cfg).await;
    assert!(matches!(no_key, Err(Error::KeyNeeded(_))), "{:?}", no_key.err());
    assert!(asked.lock().unwrap().is_empty(), "asked: {:?}", asked.lock().unwrap());
}

/// A relay the server cannot reach (a wrong socket path, `~` that the server does not expand,
/// a port nothing listens on) is reported when the tunnel opens, not as a connection reset
/// later.
#[tokio::test(flavor = "multi_thread")]
async fn unreachable_relay_is_reported() {
    let (Some(_wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("{SKIP}");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for remote in [
        RemoteTarget::Unix("~/.local/share/weechat/relay-api.sock".into()),
        RemoteTarget::Tcp { host: "localhost".into(), port: 1 },
    ] {
        let cfg = config(&sshd, remote, &dir);
        match Tunnel::open(&cfg).await {
            Err(Error::Remote(target, _)) => assert!(target.contains("relay-api.sock") || target.contains(":1"), "{target}"),
            other => panic!("expected Error::Remote, got {:?}", other.err()),
        }
    }
}
