//! Managing the rest of a real weechat-headless through Blether's connection (crate::admin):
//! filters, ignores, channels against a real IRC server (ergo), aliases, triggers, plugins,
//! secured data, the relay, proxies and WeeChat's files.

use std::sync::Arc;
use std::time::Duration;

use blether_lib::admin::{Filter, FilterAction};
use blether_lib::core::{ConnState, Core, Shell, UiEvent};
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

async fn connected(wc: &tk::TestWeechat) -> Arc<Core> {
    let shell = Arc::new(Quiet::default());
    let core = Core::new(shell.clone(), Prefs::default());
    let profile = Profile {
        id: "admin".into(),
        name: "admin".into(),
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
    core
}

async fn until<F: std::future::Future<Output = bool>>(what: &str, mut f: impl FnMut() -> F) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !f().await {
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_are_listed_added_edited_switched_and_deleted() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let f = core.filters().await.unwrap();
    assert_eq!(f.enabled, Some(true));
    assert!(f.filters.is_empty(), "{f:?}");

    let smart = Filter { name: "smart".into(), enabled: true, buffers: vec!["irc.*".into()], tags: "irc_smart_filter".into(), regex: "*".into() };
    core.save_filter(&smart, None).await.unwrap();
    let text = Filter { name: "bots".into(), enabled: true, buffers: vec!["irc.libera.#a".into(), "irc.libera.#b".into()], tags: "*".into(), regex: "!^bot\\t.* / x".into() };
    core.save_filter(&text, None).await.unwrap();
    let f = core.filters().await.unwrap();
    assert_eq!(f.filters, [text.clone(), smart.clone()]);

    // Edited: renamed and switched off in one save.
    let renamed = Filter { name: "robots".into(), enabled: false, ..text.clone() };
    core.save_filter(&renamed, Some("bots")).await.unwrap();
    core.filter_action(FilterAction::Disable, "smart").await.unwrap();
    let f = core.filters().await.unwrap();
    assert_eq!(f.filters.iter().map(|f| (f.name.as_str(), f.enabled)).collect::<Vec<_>>(), [("robots", false), ("smart", false)]);
    assert_eq!(f.filters[0].regex, text.regex);
    core.filter_action(FilterAction::Enable, "smart").await.unwrap();
    assert!(core.filters().await.unwrap().filters[1].enabled);

    core.set_filtering(false).await.unwrap();
    assert_eq!(core.filters().await.unwrap().enabled, Some(false));
    core.set_filtering(true).await.unwrap();
    assert_eq!(core.filters().await.unwrap().enabled, Some(true));

    core.filter_action(FilterAction::Delete, "robots").await.unwrap();
    assert_eq!(core.filters().await.unwrap().filters.len(), 1);
    // Saved in weechat.conf.
    until("saved", || async { std::fs::read_to_string(wc.dir().join("weechat.conf")).unwrap_or_default().contains("smart = on;irc.*;irc_smart_filter;*") }).await;
    assert!(core.save_filter(&Filter { name: "a b".into(), ..smart.clone() }, None).await.is_err());
    assert!(core.filter_action(FilterAction::Delete, "x /quit").await.is_err());
}
