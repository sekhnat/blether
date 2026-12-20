//! Managing the rest of a real weechat-headless through Blether's connection (crate::admin):
//! filters, ignores, channels against a real IRC server (ergo), aliases, triggers, plugins,
//! secured data, the relay, proxies and WeeChat's files.

use std::sync::Arc;
use std::time::Duration;

use blether_lib::admin::{
    AccountAction, Alias, ChannelChange, Filter, FilterAction, ListMode, NewRelayPort, OurRelay, PluginAction, ProxyForm, Trigger, TriggerAction,
};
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
    let text = Filter {
        name: "bots".into(),
        enabled: true,
        buffers: vec!["irc.libera.#a".into(), "irc.libera.#b".into()],
        tags: "*".into(),
        regex: "!^bot\\t.* / x".into(),
    };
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
    until("saved", || async {
        std::fs::read_to_string(wc.dir().join("weechat.conf")).unwrap_or_default().contains("smart = on;irc.*;irc_smart_filter;*")
    })
    .await;
    assert!(core.save_filter(&Filter { name: "a b".into(), ..smart.clone() }, None).await.is_err());
    assert!(core.filter_action(FilterAction::Delete, "x /quit").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn ignores_are_listed_added_and_deleted() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    assert!(core.ignores().await.unwrap().is_empty());
    core.add_ignore("spam*", None, None).await.unwrap();
    core.add_ignore("b@example.org", Some("libera"), Some("#rust")).await.unwrap();
    core.add_ignore("re:^bot[0-9]$", Some("oftc"), None).await.unwrap();
    let list = core.ignores().await.unwrap();
    assert_eq!(
        list.iter().map(|i| (i.mask.as_str(), i.server.as_str(), i.channel.as_str())).collect::<Vec<_>>(),
        [("^spam.*$", "*", "*"), ("^b@example\\.org$", "libera", "#rust"), ("^^bot[0-9]$$", "oftc", "*"),]
    );
    // The first one deleted: the others' numbers change, and the right one still goes.
    core.delete_ignore(&list[0]).await.unwrap();
    core.delete_ignore(&list[2]).await.unwrap();
    let left = core.ignores().await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].number, left[0].mask.as_str()), (1, "^b@example\\.org$"));
    assert!(core.delete_ignore(&list[2]).await.is_err());
    assert!(core.add_ignore("a b", None, None).await.is_err());
    // Two deleted at once (two clicks): each waits for the other, and the right ones go.
    for mask in ["one", "two", "three"] {
        core.add_ignore(mask, None, None).await.unwrap();
    }
    let list = core.ignores().await.unwrap();
    let (a, b) = tokio::join!(core.delete_ignore(&list[1]), core.delete_ignore(&list[3]));
    a.unwrap();
    b.unwrap();
    let left = core.ignores().await.unwrap();
    assert_eq!(left.iter().map(|i| i.mask.as_str()).collect::<Vec<_>>(), ["^b@example\\.org$", "^two$"]);
    until("saved", || async { std::fs::read_to_string(wc.dir().join("irc.conf")).unwrap_or_default().contains("example") }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_is_read_and_changed() {
    let Some(ergo) = tk::TestErgo::start() else { return };
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    core.run_commands(
        "core.weechat",
        &[
            format!("/server add ergo 127.0.0.1/{} -notls -nicks=chanop -autojoin=#other", ergo.port),
            "/set irc.server.ergo.anti_flood 0".into(),
            "/connect ergo".into(),
        ],
    )
    .await
    .unwrap();
    until("connected", || async { core.network_connected("ergo") }).await;
    core.join_channel("ergo", "#live", None).await.unwrap();
    until("joined", || async { core.has_buffer("irc.ergo.#live") }).await;
    // The user created it: an operator.
    let change = |c: ChannelChange| {
        let core = core.clone();
        async move { core.change_channel("ergo", "#live", &c, Some("s3cret")).await.unwrap() }
    };
    change(ChannelChange::Topic { text: "Hello there".into() }).await;
    change(ChannelChange::Mode { letter: 'm', on: true }).await;
    change(ChannelChange::Key { key: Some("s3cret".into()) }).await;
    change(ChannelChange::Limit { limit: Some(12) }).await;
    until("topic and modes", || async {
        let i = core.channel_info("ergo", "#live").await.unwrap();
        i.topic == "Hello there" && i.modes.contains('m') && i.key.as_deref() == Some("s3cret") && i.limit == Some(12)
    })
    .await;
    let i = core.channel_info("ergo", "#live").await.unwrap();
    assert!(!i.autojoin);

    change(ChannelChange::List { mode: ListMode::Bans, mask: "bad!*@*".into(), add: true }).await;
    change(ChannelChange::List { mode: ListMode::Exceptions, mask: "good!*@*".into(), add: true }).await;
    until("ban listed", || async { core.channel_mode_list("ergo", "#live", ListMode::Bans).await.unwrap().iter().any(|e| e.mask == "bad!*@*") })
        .await;
    let bans = core.channel_mode_list("ergo", "#live", ListMode::Bans).await.unwrap();
    assert!(bans[0].about.contains("chanop"), "{bans:?}");
    assert_eq!(core.channel_mode_list("ergo", "#live", ListMode::Exceptions).await.unwrap()[0].mask, "good!*@*");
    assert!(core.channel_mode_list("ergo", "#live", ListMode::Invites).await.unwrap().is_empty());
    change(ChannelChange::List { mode: ListMode::Bans, mask: "bad!*@*".into(), add: false }).await;
    until("ban removed", || async { core.channel_mode_list("ergo", "#live", ListMode::Bans).await.unwrap().is_empty() }).await;

    change(ChannelChange::Key { key: None }).await;
    change(ChannelChange::Limit { limit: None }).await;
    change(ChannelChange::Mode { letter: 'm', on: false }).await;
    change(ChannelChange::Topic { text: "".into() }).await;
    change(ChannelChange::Autojoin { on: true }).await;
    until("cleared, joined on start", || async {
        let i = core.channel_info("ergo", "#live").await.unwrap();
        i.topic.is_empty() && !i.modes.contains('m') && i.key.is_none() && i.limit.is_none() && i.autojoin
    })
    .await;
    until("saved", || async {
        std::fs::read_to_string(wc.dir().join("irc.conf"))
            .unwrap_or_default()
            .lines()
            .any(|l| l.starts_with("ergo.autojoin =") && l.contains("#live"))
    })
    .await;
    change(ChannelChange::Autojoin { on: false }).await;
    until("not joined on start", || async { !core.channel_info("ergo", "#live").await.unwrap().autojoin }).await;
    change(ChannelChange::Invite { nick: "nobody".into() }).await;
    assert!(core.channel_info("ergo", "#nowhere").await.is_err());
    assert!(core.change_channel("ergo", "#live", &ChannelChange::Mode { letter: 'o', on: true }, None).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_is_registered_identified_and_used_for_sasl() {
    let Some(ergo) = tk::TestErgo::start() else { return };
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    core.run_commands(
        "core.weechat",
        &[format!("/server add ergo 127.0.0.1/{} -notls -nicks=acct", ergo.port), "/set irc.server.ergo.anti_flood 0".into(), "/connect ergo".into()],
    )
    .await
    .unwrap();
    until("connected", || async { core.network_connected("ergo") }).await;

    let r = core.account_action("ergo", &AccountAction::Register { password: "hunter22".into(), email: None }).await.unwrap();
    assert!(r.messages.iter().any(|m| m.contains("Account created")), "{r:?}");
    let r = core.account_action("ergo", &AccountAction::Identify { account: Some("acct".into()), password: "hunter22".into() }).await.unwrap();
    assert!(!r.messages.is_empty(), "{r:?}");
    let r = core.account_action("ergo", &AccountAction::Ghost { nick: "nobody".into() }).await.unwrap();
    assert!(!r.messages.is_empty(), "{r:?}");
    assert!(core.account_action("ergo", &AccountAction::Identify { account: None, password: "two words".into() }).await.is_err());
    assert!(core.account_action("nowhere", &AccountAction::Ghost { nick: "x".into() }).await.is_err());

    // No SASL: the reconnection says nothing of it.
    assert_eq!(core.test_sign_in("ergo").await.unwrap().ok, None);
    until("connected again", || async { core.network_connected("ergo") }).await;
    // SASL with the account, then with a wrong password.
    core.run_commands("core.weechat", &["/set irc.server.ergo.sasl_username acct".into(), "/set irc.server.ergo.sasl_password hunter22".into()])
        .await
        .unwrap();
    let r = core.test_sign_in("ergo").await.unwrap();
    assert_eq!(r.ok, Some(true), "{r:?}");
    until("connected again", || async { core.network_connected("ergo") }).await;
    core.run_commands("core.weechat", &["/set irc.server.ergo.sasl_password wrong".into(), "/set irc.server.ergo.sasl_fail continue".into()])
        .await
        .unwrap();
    let r = core.test_sign_in("ergo").await.unwrap();
    assert_eq!(r.ok, Some(false), "{r:?}");
    assert!(!r.messages.is_empty());
    core.reconnect_all().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn aliases_are_listed_added_edited_and_deleted() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let defaults = core.aliases().await.unwrap();
    assert!(defaults.iter().any(|a| a.name == "j" && a.command == "join"), "{defaults:?}");

    let hi = Alias { name: "hi".into(), command: "/say hello $1;/say \"bye\"".into(), completion: Some("%(nicks)".into()) };
    core.save_alias(&hi, None).await.unwrap();
    until("added", || async { core.aliases().await.unwrap().contains(&hi) }).await;
    let hey = Alias { name: "hey".into(), command: "/say hey".into(), completion: None };
    core.save_alias(&hey, Some("hi")).await.unwrap();
    until("renamed, completion dropped", || async {
        let a = core.aliases().await.unwrap();
        a.contains(&hey) && !a.iter().any(|a| a.name == "hi")
    })
    .await;
    core.delete_alias("j").await.unwrap();
    core.delete_alias("hey").await.unwrap();
    until("deleted", || async { !core.aliases().await.unwrap().iter().any(|a| a.name == "j" || a.name == "hey") }).await;
    core.restore_aliases().await.unwrap();
    until("restored", || async { core.aliases().await.unwrap().iter().any(|a| a.name == "j") }).await;
    until("saved", || async { std::fs::read_to_string(wc.dir().join("alias.conf")).unwrap_or_default().contains("j = \"join\"") }).await;
    assert!(core.save_alias(&Alias { name: "a b".into(), ..hey.clone() }, None).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn triggers_are_listed_added_edited_switched_and_restored() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let t = core.triggers().await.unwrap();
    assert!(t.triggers.iter().any(|t| t.name == "beep" && t.enabled && t.hook == "print"), "{t:?}");
    assert!(t.defaults.contains(&"beep".to_owned()));

    let hi = Trigger {
        name: "hi".into(),
        enabled: true,
        hook: "command_run".into(),
        arguments: "/hi".into(),
        command: "/print -core said \"hi\" \\o/".into(),
        return_code: "ok_eat".into(),
        post_action: "none".into(),
        ..Default::default()
    };
    core.save_trigger(&hi, None).await.unwrap();
    until("added", || async { core.triggers().await.unwrap().triggers.contains(&hi) }).await;
    assert!(core.save_trigger(&hi, None).await.is_err(), "a second one of the same name");
    // It runs: /hi prints in the core buffer.
    core.run_commands("core.weechat", &["/hi".into()]).await.unwrap();

    let renamed = Trigger { name: "hello".into(), enabled: false, conditions: "${tg_argv1} != x".into(), ..hi.clone() };
    core.save_trigger(&renamed, Some("hi")).await.unwrap();
    until("edited", || async {
        let t = core.triggers().await.unwrap().triggers;
        t.contains(&renamed) && !t.iter().any(|t| t.name == "hi")
    })
    .await;
    core.trigger_action(TriggerAction::Enable, "hello").await.unwrap();
    core.trigger_action(TriggerAction::Restart, "hello").await.unwrap();
    until("enabled", || async { core.triggers().await.unwrap().triggers.iter().any(|t| t.name == "hello" && t.enabled) }).await;
    core.trigger_action(TriggerAction::Delete, "hello").await.unwrap();
    core.trigger_action(TriggerAction::Delete, "beep").await.unwrap();
    until("deleted", || async { !core.triggers().await.unwrap().triggers.iter().any(|t| t.name == "hello" || t.name == "beep") }).await;
    core.trigger_action(TriggerAction::Restore, "beep").await.unwrap();
    until("restored", || async { core.triggers().await.unwrap().triggers.iter().any(|t| t.name == "beep") }).await;
    until("saved", || async { std::fs::read_to_string(wc.dir().join("trigger.conf")).unwrap_or_default().contains("beep.hook = print") }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn plugins_are_listed_unloaded_loaded_and_kept_from_loading() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let p = core.plugins().await.unwrap();
    let get = |p: &blether_lib::admin::Plugins, n: &str| p.plugins.iter().find(|x| x.name == n).cloned();
    assert!(get(&p, "relay").is_some_and(|r| r.loaded && r.autoload), "{p:?}");
    assert!(get(&p, "typing").is_some_and(|t| t.loaded), "{p:?}");
    assert!(core.plugin_action(PluginAction::Unload, "relay").await.is_err());

    core.plugin_action(PluginAction::Unload, "typing").await.unwrap();
    until("unloaded", || async { get(&core.plugins().await.unwrap(), "typing").is_some_and(|t| !t.loaded) }).await;
    core.plugin_action(PluginAction::Load, "typing").await.unwrap();
    until("loaded", || async { get(&core.plugins().await.unwrap(), "typing").is_some_and(|t| t.loaded) }).await;
    core.plugin_action(PluginAction::Reload, "typing").await.unwrap();

    core.set_plugin_autoload("typing", false).await.unwrap();
    let p = core.plugins().await.unwrap();
    assert!(get(&p, "typing").is_some_and(|t| !t.autoload) && p.autoload.contains("!typing"), "{p:?}");
    core.set_plugin_autoload("typing", true).await.unwrap();
    assert!(get(&core.plugins().await.unwrap(), "typing").is_some_and(|t| t.autoload));
    until("still connected", || async { core.plugins().await.is_ok() }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_relay_is_read_and_changed() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let ours = OurRelay { path: Some(wc.socket.display().to_string()), ..Default::default() };
    let r = core.relay(&ours).await.unwrap();
    let names: Vec<(&str, bool)> = r.ports.iter().map(|p| (p.name.as_str(), p.ours)).collect();
    assert_eq!(names, [("ipv4.api", false), ("unix.api", true)], "{r:?}");
    assert!(r.password && !r.password_secured && !r.totp);
    assert!(r.clients.iter().any(|c| c.protocol == "api"), "{r:?}");

    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    core.add_relay_port(&NewRelayPort { protocol: "weechat".into(), tls: false, ip: Some("ipv4".into()), port: Some(free), path: None })
        .await
        .unwrap();
    until("added", || async { core.relay(&ours).await.unwrap().ports.iter().any(|p| p.name == "ipv4.weechat" && p.port == Some(free)) }).await;
    core.delete_relay_port("ipv4.weechat", &ours).await.unwrap();
    until("removed", || async { !core.relay(&ours).await.unwrap().ports.iter().any(|p| p.name == "ipv4.weechat") }).await;
    assert!(core.delete_relay_port("unix.api", &ours).await.is_err(), "Blether's own");

    // A new password: a new client signs in with it, not the old one.
    core.set_relay_password("n3w pass").await.unwrap();
    assert!(core.set_relay_password("").await.is_err());
    assert!(!signs_in(&wc, tk::PASSWORD).await);
    assert!(signs_in(&wc, "n3w pass").await);

    // Kept in the secured data when it was there.
    core.run_commands("core.weechat", &["/secure set relay_pw n3w pass".into(), "/set relay.network.password \"${sec.data.relay_pw}\"".into()])
        .await
        .unwrap();
    until("secured", || async { core.relay(&ours).await.unwrap().password_secured }).await;
    core.set_relay_password("third").await.unwrap();
    assert!(core.relay(&ours).await.unwrap().password_secured);
    assert!(signs_in(&wc, "third").await);

    let secret = blether_lib::admin::new_totp_secret().unwrap();
    core.set_relay_totp(Some(&secret)).await.unwrap();
    assert!(core.relay(&ours).await.unwrap().totp);
    core.set_relay_totp(None).await.unwrap();
    assert!(!core.relay(&ours).await.unwrap().totp);
    core.reload_relay_certificate().await.unwrap();
}

/// Whether a new client gets in with this password (connected within 5 s).
async fn signs_in(wc: &tk::TestWeechat, password: &str) -> bool {
    let shell = Arc::new(Quiet::default());
    let core = Core::new(shell.clone(), Prefs::default());
    let profile = Profile {
        id: "other".into(),
        name: "other".into(),
        target: Target::Unix { path: wc.socket.display().to_string() },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    };
    let _ = core.connect(&profile, Credentials::new(password)).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut ok = false;
    while tokio::time::Instant::now() < deadline {
        if *shell.connected.lock().unwrap() {
            ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    core.disconnect().await;
    ok
}

#[tokio::test(flavor = "multi_thread")]
async fn proxies_are_added_edited_used_and_deleted() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    core.run_commands("core.weechat", &["/server add net 127.0.0.1/6667".into()]).await.unwrap();
    until("network", || async { core.proxies().await.unwrap().networks.len() == 1 }).await;
    assert!(core.proxies().await.unwrap().proxies.is_empty());

    let tor = ProxyForm {
        name: "tor".into(),
        kind: "socks5".into(),
        address: "127.0.0.1".into(),
        port: 9050,
        ipv6: "disable".into(),
        username: "me".into(),
        password: Some("s3cret".into()),
    };
    core.save_proxy(&tor).await.unwrap();
    until("added", || async { core.proxies().await.unwrap().proxies.len() == 1 }).await;
    let p = core.proxies().await.unwrap().proxies.pop().unwrap();
    assert_eq!(
        (p.kind.as_str(), p.address.as_str(), p.port, p.ipv6.as_str(), p.username.as_str(), p.password),
        ("socks5", "127.0.0.1", 9050, "disable", "me", true)
    );
    // Edited, its password kept.
    core.save_proxy(&ProxyForm { kind: "http".into(), port: 3128, password: None, ..tor.clone() }).await.unwrap();
    until("edited", || async { core.proxies().await.unwrap().proxies.first().is_some_and(|p| p.kind == "http" && p.port == 3128 && p.password) })
        .await;

    core.set_network_proxy("net", Some("tor")).await.unwrap();
    until("used", || async { core.proxies().await.unwrap().networks == [("net".to_owned(), Some("tor".to_owned()))] }).await;
    core.set_network_proxy("net", None).await.unwrap();
    until("as the default", || async { core.proxies().await.unwrap().networks == [("net".to_owned(), None)] }).await;

    core.delete_proxy("tor").await.unwrap();
    until("deleted", || async { core.proxies().await.unwrap().proxies.is_empty() }).await;
    until("its secret gone", || async { !core.secured_data().await.unwrap().names.contains(&"blether_proxy_tor".to_owned()) }).await;
    assert!(core.save_proxy(&ProxyForm { kind: "ftp".into(), ..tor }).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn weechats_files_are_saved_and_read_again() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let conf = || std::fs::read_to_string(wc.dir().join("weechat.conf")).unwrap_or_default();
    // Changed without saving, then saved.
    core.run_commands("core.weechat", &["/set weechat.look.prefix_suffix \"x\"".into()]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!conf().contains("prefix_suffix = \"x\""));
    core.save_config().await.unwrap();
    until("saved", || async { conf().contains("prefix_suffix = \"x\"") }).await;
    // Changed without saving, then read again: back to what the file has.
    core.run_commands("core.weechat", &["/set weechat.look.prefix_suffix \"y\"".into()]).await.unwrap();
    core.reload_config().await.unwrap();
    until("reloaded", || async {
        core.options(&["weechat.look.prefix_suffix".into()]).await.unwrap().pop().and_then(|o| o.value).as_deref() == Some("x")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn log_levels_are_set_and_removed() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    core.set_log_level("irc.libera.#rust", Some(3)).await.unwrap();
    core.set_log_level("core.weechat", Some(0)).await.unwrap();
    until("set", || async { core.option_names("logger.level.").await.unwrap().len() == 2 }).await;
    let v = core.options(&["logger.level.irc.libera.#rust".into()]).await.unwrap();
    assert_eq!(v[0].value.as_deref(), Some("3"));
    core.set_log_level("irc.libera.#rust", None).await.unwrap();
    until("removed", || async { core.option_names("logger.level.").await.unwrap() == ["logger.level.core.weechat"] }).await;
    until("saved", || async { std::fs::read_to_string(wc.dir().join("logger.conf")).unwrap_or_default().contains("core.weechat = 0") }).await;
    assert!(core.set_log_level("irc", Some(12)).await.is_err());
}
