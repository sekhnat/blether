//! WeeChat's secured data managed from Blether (Settings → Secured data): names listed, set,
//! found in options, deleted; the passphrase set (and kept by Blether) and removed. Against a
//! real weechat-headless. Its own test binary: it points the secret store at a temporary
//! directory.

// `std::env::set_var` is unsafe (edition 2024): this binary sets the environment once, before
// anything reads it.
#![allow(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use blether_lib::core::{ConnState, Core, Shell, UiEvent};
use blether_lib::secrets::{self, Kind};
use blether_lib::settings::{Prefs, Profile, Target};
use weechat_api::Credentials;
use weechat_testkit as tk;

#[derive(Default)]
struct Quiet {
    connected: std::sync::Mutex<bool>,
}

impl Shell for Quiet {
    fn emit(&self, event: UiEvent) {
        if let UiEvent::Status { status } = event {
            *self.connected.lock().unwrap() = status.state == ConnState::Connected;
        }
    }
    fn alert(&self, _alert: blether_lib::core::Alert) {}
    fn unread_changed(&self, _total: weechat_model::Hotlist) {}
}

async fn until<F: std::future::Future<Output = bool>>(what: &str, mut f: impl FnMut() -> F) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !f().await {
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn secured_data_and_the_passphrase_are_managed() {
    let config = tempfile::tempdir().unwrap();
    // SAFETY: set before any other thread of this test binary reads the environment.
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", config.path());
        std::env::set_var("BLETHER_SECRETS", "file");
    }
    let Some(wc) = tk::start() else { return };
    let shell = Arc::new(Quiet::default());
    let core = Core::new(shell.clone(), Prefs::default());
    let profile = Profile {
        id: "secured".into(),
        name: "secured".into(),
        target: Target::Unix { path: wc.socket.display().to_string() },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    };
    core.connect(&profile, Credentials::new(tk::PASSWORD)).await.unwrap();
    until("connected", || async { *shell.connected.lock().unwrap() }).await;

    let d = core.secured_data().await.unwrap();
    assert!(d.names.is_empty(), "{d:?}");
    assert_eq!(d.passphrase, Some(false));
    // The /secure buffer opened to read it is closed again.
    until("the buffer closed", || async { !core.has_buffer("core.secured_data") }).await;

    core.set_secured("one", "a value with spaces").await.unwrap();
    core.set_secured("two", "x").await.unwrap();
    until("listed", || async { core.secured_data().await.unwrap().names == ["one", "two"] }).await;
    assert!(core.set_secured("bad name", "x").await.is_err());
    core.run_commands("core.weechat", &["/set weechat.look.prefix_join \"${sec.data.one}\"".into()]).await.unwrap();
    until("used", || async { core.secured_usage("one").await.unwrap() == ["weechat.look.prefix_join"] }).await;
    assert!(core.secured_usage("two").await.unwrap().is_empty());
    core.delete_secured("two").await.unwrap();
    until("deleted", || async { core.secured_data().await.unwrap().names == ["one"] }).await;

    core.set_passphrase(Some("a long passphrase"), true).await.unwrap();
    until("encrypted", || async { core.secured_data().await.unwrap().passphrase == Some(true) }).await;
    assert_eq!(secrets::get("secured", Kind::WeechatPassphrase).as_deref(), Some("a long passphrase"));
    until("sec.conf encrypted", || async { std::fs::read_to_string(wc.dir().join("sec.conf")).unwrap_or_default().contains("__passphrase__ = on") })
        .await;

    core.set_passphrase(None, false).await.unwrap();
    until("not encrypted", || async { core.secured_data().await.unwrap().passphrase == Some(false) }).await;
    assert_eq!(secrets::get("secured", Kind::WeechatPassphrase), None);
    assert!(core.set_passphrase(Some("-delete"), false).await.is_err());
}
