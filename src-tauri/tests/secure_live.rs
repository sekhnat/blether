//! WeeChat's secured data left encrypted (`/secure`): Blether notices it, asks for the
//! passphrase, decrypts, and remembers it if asked to. Against a real weechat-headless.
//! Its own test binary, because it points the secret store at a temporary directory.

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_lib::core::{Alert, ConnState, Core, SecurePrompt, Shell, UiEvent};
use blether_lib::secrets::{self, Backend, Kind};
use blether_lib::settings::{Prefs, Profile, Target};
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
    fn secure_passphrase_saved(&self, profile_id: &str, saved: bool) {
        self.saved.lock().unwrap().push((profile_id.to_owned(), saved));
    }
}

impl Recorder {
    async fn wait<T>(&self, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(v) = f() {
                return v;
            }
            assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {what}; prompts: {:?}", self.prompts());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    fn prompts(&self) -> Vec<SecurePrompt> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                UiEvent::SecurePrompt { prompt } => Some(prompt.clone()),
                _ => None,
            })
            .collect()
    }
    async fn prompt(&self, n: usize) -> SecurePrompt {
        self.wait("a prompt", || self.prompts().into_iter().nth(n)).await
    }
    fn done(&self, id: u64) -> bool {
        self.events.lock().unwrap().iter().any(|e| matches!(e, UiEvent::SecurePromptDone { id: d } if *d == id))
    }
    fn connected(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected))
            .count()
    }
}

const PASSPHRASE: &str = "a long /secure passphrase";

fn profile(wc: &tk::TestWeechat) -> Profile {
    Profile {
        id: format!("secure-{}", std::process::id()),
        name: "Locked".into(),
        target: Target::Unix { path: wc.socket.display().to_string() },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    }
}

/// A new core connected to `wc` (off screen or not), with its recorder.
async fn connect(wc: &tk::TestWeechat, off_screen: bool) -> (Arc<Core>, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.mark_off_screen(off_screen);
    core.connect(&profile(wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait("the connection", || (rec.connected() > 0).then_some(())).await;
    (core, rec)
}

/// Lines in WeeChat's core buffer containing `text`.
fn count(wc: &tk::TestWeechat, text: &str) -> usize {
    wc.core_text(500).matches(text).count()
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Everything in one test: it changes process-wide environment (the secret store).
#[tokio::test(flavor = "multi_thread")]
async fn locked_secured_data_is_asked_for_decrypted_and_remembered() {
    let Some(mut wc) = tk::start() else { return };
    let config = tempfile::tempdir().unwrap();
    // SAFETY: set before any other thread of this test binary reads the environment.
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", config.path());
        std::env::set_var("BLETHER_SECRETS", "file");
    }
    let id = profile(&wc).id;

    // 1. Nothing encrypted: the probe finds nothing to decrypt, and nothing is asked.
    let (core, rec) = connect(&wc, false).await;
    until("the probe's answer", || count(&wc, "There is no encrypted data") == 1).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rec.prompts().is_empty());
    core.disconnect().await;

    // 2. Encrypted (WeeChat's notice at startup): asked for. A wrong passphrase is refused
    //    and the pop-up stays; the right one decrypts and is saved.
    wc.lock_secured_data(PASSPHRASE, "hunter2");
    assert!(wc.core_text(100).contains("unable to decrypt data"), "{}", wc.core_text(100));
    let (core, rec) = connect(&wc, false).await;
    let p = rec.prompt(0).await;
    assert_eq!((p.profile_id.as_str(), p.profile_name.as_str(), p.retry, p.storage), (id.as_str(), "Locked", false, Backend::File));
    assert_eq!(core.secure_prompt(), Some(p.clone()), "replayable to a late page");
    assert_eq!(count(&wc, "There is no encrypted data") + count(&wc, "Failed to decrypt data"), 0, "no probe after the notice");
    let err = core.answer_secure_prompt(p.id, Some("wrong".into()), true).await.unwrap_err();
    assert!(err.contains("did not accept"), "{err}");
    assert_eq!(core.secure_prompt(), Some(p.clone()));
    assert!(core.answer_secure_prompt(p.id, Some("-discard".into()), false).await.is_err(), "never deletes the data");
    assert_eq!(count(&wc, "All encrypted data has been deleted"), 0);
    core.answer_secure_prompt(p.id, Some(PASSPHRASE.into()), true).await.unwrap();
    assert!(rec.done(p.id));
    assert_eq!(core.secure_prompt(), None);
    assert_eq!(count(&wc, "Encrypted data has been successfully decrypted"), 1);
    assert_eq!(secrets::get(&id, Kind::WeechatPassphrase).as_deref(), Some(PASSPHRASE));
    assert_eq!(*rec.saved.lock().unwrap(), vec![(id.clone(), true)]);
    assert_eq!(rec.prompts().len(), 1);

    // WeeChat restarts, connected: encrypted again, and decrypted with the saved passphrase.
    wc.restart();
    until("the saved passphrase used", || count(&wc, "Encrypted data has been successfully decrypted") == 1).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(rec.prompts().len(), 1);
    core.disconnect().await;

    // 3. Encrypted again, its notice gone from the core buffer: the probe finds it, and the
    //    saved passphrase decrypts it without asking.
    wc.restart();
    wc.command("/buffer clear core.weechat");
    let (core, rec) = connect(&wc, false).await;
    until("the saved passphrase used", || count(&wc, "Encrypted data has been successfully decrypted") == 1).await;
    assert_eq!(count(&wc, "Failed to decrypt data: wrong passphrase?"), 1, "the probe");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rec.prompts().is_empty());
    core.disconnect().await;

    // 4. Off screen (an Android push), no probe; back on screen, it runs. A saved passphrase
    //    WeeChat refuses is removed, and the pop-up says so. "Not now" closes it…
    wc.restart();
    wc.command("/buffer clear core.weechat");
    secrets::set(&id, Kind::WeechatPassphrase, "stale").unwrap();
    let (core, rec) = connect(&wc, true).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(count(&wc, "Failed to decrypt data"), 0, "no probe off screen");
    core.set_off_screen(false).await;
    let p = rec.prompt(0).await;
    assert!(p.retry, "{p:?}");
    assert_eq!(secrets::get(&id, Kind::WeechatPassphrase), None);
    assert_eq!(rec.saved.lock().unwrap().last(), Some(&(id.clone(), false)));
    core.answer_secure_prompt(p.id, None, false).await.unwrap();
    assert!(rec.done(p.id));
    // …until WeeChat refuses something because of it.
    wc.command("/secure set other value");
    let p2 = rec.prompt(1).await;
    assert!(!p2.retry);
    // Decrypted in WeeChat itself: the pop-up closes.
    wc.command(&format!("/secure decrypt {PASSPHRASE}"));
    rec.wait("the pop-up closed", || rec.done(p2.id).then_some(())).await;
    core.disconnect().await;
    assert_eq!(core.secure_prompt(), None);
}
