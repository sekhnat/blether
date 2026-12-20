//! Sign-in methods the test sshd cannot offer (it runs unprivileged, so it cannot check an
//! account password): an SSH server in this process (russh's) that takes a password,
//! keyboard-interactive answers, or a key and then a password, as real servers are set up.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_ssh::{Config, Error, Tunnel};
use russh::keys::ssh_key::HashAlg;
use russh::server::{self, Auth, ChannelOpenHandle, Msg, Response, Session};
use russh::{Channel, MethodKind, MethodSet};
use weechat_local::ssh::RemoteTarget;
use weechat_local::ssh::askpass::{Handler, Prompt, PromptKind};

const SECRET: &str = "secret";

#[derive(Clone, Copy, PartialEq)]
enum Policy {
    /// `PasswordAuthentication yes`.
    Password,
    /// A server that takes one password attempt per connection.
    PasswordOnce,
    /// The server's own questions (PAM): one "Password: " prompt.
    Interactive,
    /// `AuthenticationMethods publickey,password`: any key, then the password.
    KeyThenPassword,
}

struct Server {
    policy: Policy,
    key_accepted: bool,
}

impl Server {
    fn methods(policy: Policy) -> MethodSet {
        let kinds: &[MethodKind] = match policy {
            Policy::Password | Policy::PasswordOnce => &[MethodKind::Password],
            Policy::Interactive => &[MethodKind::KeyboardInteractive],
            Policy::KeyThenPassword => &[MethodKind::PublicKey],
        };
        MethodSet::from(kinds)
    }
}

impl server::Handler for Server {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        let allowed = match self.policy {
            Policy::Password | Policy::PasswordOnce => true,
            Policy::KeyThenPassword => self.key_accepted,
            Policy::Interactive => false,
        };
        Ok(if allowed && password == SECRET {
            Auth::Accept
        } else if self.policy == Policy::Password {
            // As OpenSSH does: the password may be tried again.
            Auth::Reject { proceed_with_methods: Some(Self::methods(self.policy)), partial_success: false }
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey(&mut self, _user: &str, _key: server::VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        if self.policy != Policy::KeyThenPassword {
            return Ok(Auth::reject());
        }
        self.key_accepted = true;
        Ok(Auth::Reject { proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])), partial_success: true })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if self.policy != Policy::Interactive {
            return Ok(Auth::reject());
        }
        Ok(match response {
            None => Auth::Partial { name: "".into(), instructions: "".into(), prompts: vec![("Password: ".into(), false)].into() },
            Some(mut answers) => {
                if answers.next().is_some_and(|a| a.as_ref() == SECRET.as_bytes()) {
                    Auth::Accept
                } else {
                    Auth::reject()
                }
            }
        })
    }

    async fn channel_open_direct_streamlocal(
        &mut self,
        _channel: Channel<Msg>,
        _path: &str,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }
}

/// Serves one policy on a local port; returns the port and the host key's fingerprint.
async fn serve(policy: Policy) -> (u16, String) {
    let (private, _) = blether_ssh::generate_key("test-host").unwrap();
    let key = russh::keys::decode_secret_key(&private, None).unwrap();
    let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    let config = Arc::new(server::Config {
        methods: Server::methods(policy),
        keys: vec![key],
        auth_rejection_time: Duration::ZERO,
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let _ = server::run_stream(config.clone(), socket, Server { policy, key_accepted: false }).await;
        }
    });
    (port, fingerprint)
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

fn config(port: u16, host_key: String, dir: &tempfile::TempDir, prompts: Handler) -> Config {
    Config {
        host: "127.0.0.1".into(),
        port,
        user: "me".into(),
        host_key: Some(host_key),
        key: None,
        remote: RemoteTarget::Unix("/run/weechat/relay.sock".into()),
        local_socket: dir.path().join("t.sock"),
        prompts: Some(prompts),
    }
}

fn kinds(asked: &Mutex<Vec<Prompt>>) -> Vec<bool> {
    asked.lock().unwrap().iter().map(|p| matches!(p.kind, PromptKind::Password)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn password_is_asked_again_when_wrong() {
    let (port, host_key) = serve(Policy::Password).await;
    let dir = tempfile::tempdir().unwrap();
    let (handler, asked) = answers(vec!["wrong", SECRET]);
    let tunnel = Tunnel::open(&config(port, host_key, &dir, handler)).await;
    assert!(tunnel.is_ok(), "{:?}", tunnel.err());
    assert_eq!(kinds(&asked), [true, true], "a password prompt, twice");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_the_server_refuses_falls_back_to_the_password() {
    let (port, host_key) = serve(Policy::Password).await;
    let dir = tempfile::tempdir().unwrap();
    let (handler, asked) = answers(vec![SECRET]);
    let mut cfg = config(port, host_key, &dir, handler);
    cfg.key = Some(blether_ssh::generate_key("me@phone").unwrap().0);
    let tunnel = Tunnel::open(&cfg).await;
    assert!(tunnel.is_ok(), "{:?}", tunnel.err());
    assert_eq!(kinds(&asked), [true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn keyboard_interactive_password() {
    let (port, host_key) = serve(Policy::Interactive).await;
    let dir = tempfile::tempdir().unwrap();
    let (handler, asked) = answers(vec!["wrong", SECRET]);
    let tunnel = Tunnel::open(&config(port, host_key, &dir, handler)).await;
    assert!(tunnel.is_ok(), "{:?}", tunnel.err());
    assert_eq!(kinds(&asked), [true, true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn key_then_password() {
    let (port, host_key) = serve(Policy::KeyThenPassword).await;
    let dir = tempfile::tempdir().unwrap();
    let (handler, asked) = answers(vec![SECRET]);
    let mut cfg = config(port, host_key.clone(), &dir, handler);
    cfg.key = Some(blether_ssh::generate_key("me@phone").unwrap().0);
    let tunnel = Tunnel::open(&cfg).await;
    assert!(tunnel.is_ok(), "{:?}", tunnel.err());
    assert_eq!(kinds(&asked), [true]);

    // Without the key, the server takes nothing else.
    let (handler, asked) = answers(vec![SECRET]);
    let dir = tempfile::tempdir().unwrap();
    let no_key = Tunnel::open(&config(port, host_key, &dir, handler)).await;
    assert!(matches!(no_key, Err(Error::KeyNeeded(_))), "{:?}", no_key.err());
    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn three_wrong_passwords_give_up() {
    let (port, host_key) = serve(Policy::Password).await;
    let dir = tempfile::tempdir().unwrap();
    let (handler, asked) = answers(vec!["a", "b", "c", SECRET]);
    let tunnel = Tunnel::open(&config(port, host_key, &dir, handler)).await;
    assert!(matches!(tunnel, Err(Error::Auth(_))), "{:?}", tunnel.err());
    assert_eq!(asked.lock().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_allows_one_attempt_is_not_asked_again() {
    let (port, host_key) = serve(Policy::PasswordOnce).await;
    let dir = tempfile::tempdir().unwrap();
    let (handler, asked) = answers(vec!["wrong", SECRET]);
    let tunnel = Tunnel::open(&config(port, host_key, &dir, handler)).await;
    assert!(matches!(tunnel, Err(Error::Auth(_))), "{:?}", tunnel.err());
    assert_eq!(asked.lock().unwrap().len(), 1);
}
