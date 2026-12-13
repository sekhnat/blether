//! SSH password/passphrase prompts end to end: a real sshd with a passphrase-protected key,
//! real `ssh`, and the real `blether` binary as `SSH_ASKPASS`, answering through the core.
//! Its own test binary, because it points the secret store at a temporary directory.

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_lib::core::{Alert, ConnState, Core, Problem, Shell, UiEvent};
use blether_lib::secrets::{self, Backend, Kind};
use blether_lib::settings::{Prefs, Profile, Target};
use blether_lib::ssh_login::{SshAnswer, SshPrompt, SshPromptKind};
use weechat_api::Credentials;
use weechat_model::Hotlist;
use weechat_testkit as tk;

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<UiEvent>>,
    saved: Mutex<Vec<(String, bool)>>,
}

impl Shell for Recorder {
    fn emit(&self, event: UiEvent) {
        self.events.lock().unwrap().push(event);
    }
    fn alert(&self, _: Alert) {}
    fn unread_changed(&self, _: Hotlist) {}
    fn ssh_secret_saved(&self, profile_id: &str, saved: bool) {
        self.saved.lock().unwrap().push((profile_id.to_owned(), saved));
    }
}

impl Recorder {
    async fn wait<T>(&self, mut f: impl FnMut() -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(v) = f() {
                return v;
            }
            assert!(tokio::time::Instant::now() < deadline, "timed out; events: {:#?}", self.statuses());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    fn prompts(&self) -> Vec<SshPrompt> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                UiEvent::SshPrompt { prompt } => Some(prompt.clone()),
                _ => None,
            })
            .collect()
    }
    async fn prompt(&self, n: usize) -> SshPrompt {
        self.wait(|| self.prompts().into_iter().nth(n)).await
    }
    fn connected(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected))
            .count()
    }
    fn statuses(&self) -> Vec<String> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                UiEvent::Status { status } => Some(format!("{:?} {:?} {:?}", status.state, status.message, status.problem)),
                UiEvent::SshPrompt { prompt } => Some(format!("prompt {} {:?} retry={}", prompt.id, prompt.kind, prompt.retry)),
                _ => None,
            })
            .collect()
    }
}

fn answer(secret: &str, save: bool) -> Option<SshAnswer> {
    Some(SshAnswer { secret: secret.into(), save })
}

const PASSPHRASE: &str = "correct horse";

/// Everything in one test: it changes process-wide environment (the secret store).
#[tokio::test(flavor = "multi_thread")]
async fn ssh_prompts_ask_retry_save_reuse_cancel() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start_with_passphrase(PASSPHRASE)) else {
        eprintln!("SKIP: needs weechat-headless and OpenSSH");
        return;
    };
    let config = tempfile::tempdir().unwrap();
    // SAFETY: set before any other thread of this test binary reads the environment.
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", config.path());
        std::env::set_var("BLETHER_SECRETS", "file");
    }

    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.set_askpass_program(Some(env!("CARGO_BIN_EXE_blether").into()));
    let profile = Profile {
        id: format!("ssh-prompt-{}", std::process::id()),
        name: "Encrypted key".into(),
        target: Target::Ssh {
            destination: sshd.destination(),
            port: Some(sshd.port),
            remote_socket: Some(wc.socket.display().to_string()),
            remote_port: None,
            options: sshd.client_options(),
            host_key: None,
            public_key: None,
        },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    };
    let connect = |core: &Arc<Core>| {
        let (core, profile) = (core.clone(), profile.clone());
        tokio::spawn(async move { core.connect(&profile, Credentials::new(tk::PASSWORD)).await })
    };

    // 1. The passphrase is asked for; a wrong answer is asked again as a retry.
    let pending = connect(&core);
    let p = rec.prompt(0).await;
    assert_eq!(p.kind, SshPromptKind::Passphrase);
    assert!(p.key.as_deref().is_some_and(|k| k.ends_with("client_key")), "{p:?}");
    assert!(!p.retry && p.can_save);
    assert_eq!(p.storage, Backend::File);
    assert_eq!(p.profile_name, "Encrypted key");
    assert_eq!(core.ssh_prompts(), vec![p.clone()], "pending prompts are replayable");
    core.answer_ssh_prompt(p.id, answer("wrong", true));
    let p2 = rec.prompt(1).await;
    assert!(p2.retry, "{p2:?}");
    assert!(secrets::get(&profile.id, Kind::SshPassphrase).is_none(), "nothing saved before the tunnel opens");

    // 2. The right one connects and is saved (only now).
    core.answer_ssh_prompt(p2.id, answer(PASSPHRASE, true));
    pending.await.unwrap().unwrap_or_else(|e| panic!("{e}\n{}", sshd.log()));
    rec.wait(|| (rec.connected() >= 1).then_some(())).await;
    assert!(core.ssh_prompts().is_empty());
    assert_eq!(secrets::get(&profile.id, Kind::SshPassphrase).as_deref(), Some(PASSPHRASE));
    assert_eq!(*rec.saved.lock().unwrap(), vec![(profile.id.clone(), true)]);

    // 3. A dropped SSH connection reconnects without asking.
    assert!(sshd.drop_connections() > 0);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while rec.connected() < 2 {
        assert!(tokio::time::Instant::now() < deadline, "no reconnect: {:#?}\n{}", rec.statuses(), sshd.log());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(rec.prompts().len(), 2);

    // 4. A new connection uses the saved passphrase.
    core.disconnect().await;
    connect(&core).await.unwrap().unwrap();
    rec.wait(|| (rec.connected() >= 3).then_some(())).await;
    assert_eq!(rec.prompts().len(), 2);
    assert_eq!(sshd.log().matches("Accepted publickey").count(), 3, "{}", sshd.log());

    // 5. Without a saved one it asks; Cancel fails the connection, and nothing retries.
    core.disconnect().await;
    secrets::delete_kind(&profile.id, Kind::SshPassphrase);
    let pending = connect(&core);
    let p3 = rec.prompt(2).await;
    assert!(!p3.retry);
    core.answer_ssh_prompt(p3.id, None);
    let err = pending.await.unwrap().expect_err("cancelled");
    assert_eq!(err, "SSH login cancelled");
    let st = core.status();
    assert_eq!(st.state, ConnState::Failed);
    assert_eq!(st.problem, Some(Problem::Setup { message: err }));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(rec.prompts().len(), 3, "no further prompts after cancel");

    // 6. While a prompt is open, nothing waits for its answer; disconnecting withdraws it.
    let pending = connect(&core);
    let p4 = rec.prompt(3).await;
    tokio::time::timeout(Duration::from_secs(2), core.retry_now()).await.expect("retry_now waited for the prompt");
    tokio::time::timeout(Duration::from_secs(2), core.network_changed()).await.expect("network_changed waited for the prompt");
    tokio::time::timeout(Duration::from_secs(2), core.connection_info()).await.expect("connection_info waited for the prompt").expect_err("not connected yet");
    assert_eq!(core.ssh_prompts(), vec![p4.clone()], "the prompt is still open");
    core.disconnect().await;
    assert!(pending.await.unwrap().is_err());
    assert!(core.ssh_prompts().is_empty());
    assert!(rec.events.lock().unwrap().iter().any(|e| matches!(e, UiEvent::SshPromptDone { id } if *id == p4.id)));

    // 7. An unknown host key is refused without asking the user.
    let mut unknown = profile.clone();
    let known_hosts = config.path().join("empty_known_hosts");
    std::fs::write(&known_hosts, "").unwrap();
    if let Target::Ssh { options, .. } = &mut unknown.target {
        options.retain(|o| !o.starts_with("UserKnownHostsFile=") && !o.starts_with("StrictHostKeyChecking="));
        options.push(format!("UserKnownHostsFile={}", known_hosts.display()));
        options.push("StrictHostKeyChecking=ask".into());
    }
    let before = rec.prompts().len();
    let err = core.connect(&unknown, Credentials::new(tk::PASSWORD)).await.expect_err("unknown host key");
    assert!(err.contains("host key is not known"), "{err}");
    assert_eq!(rec.prompts().len(), before);
    core.disconnect().await;
}
