//! Managing a real weechat-headless through Blether's connection (crate::admin): its
//! networks against a real IRC server (ergo), the channels of a network (`/list`), its options
//! and their help, and its scripts, installed from a repository served here.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use blether_lib::admin::{OptionKind, ScriptAction};
use blether_lib::core::{ConnState, Core, Shell, UiEvent};
use blether_lib::irc_setup::{IrcSetup, SignIn, setup_commands};
use blether_lib::settings::{Prefs, Profile, Target};
use sha2::Digest;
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
async fn options_are_read_set_reset_and_explained() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;

    let names = core.option_names("weechat.look.").await.unwrap();
    assert!(names.iter().any(|n| n == "weechat.look.highlight"), "{names:?}");
    assert!(core.option_names("no.such.").await.unwrap().is_empty());

    let opts = core
        .options(&[
            "weechat.look.highlight".into(),
            "weechat.look.align_end_of_lines".into(),
            "weechat.look.bar_more_down".into(),
            "no.such.option".into(),
        ])
        .await
        .unwrap();
    assert_eq!(opts.len(), 3, "{opts:?}");
    assert_eq!(opts[0].kind, OptionKind::String);
    assert_eq!(opts[1].kind, OptionKind::Enum);
    assert!(opts[1].choices.contains(&"prefix".to_owned()));

    // A string with quotes and a backslash goes through as it is.
    let set = core.set_option("weechat.look.highlight", Some(r#"say "hi" \o/"#)).await.unwrap();
    assert_eq!(set.value.as_deref(), Some(r#"say "hi" \o/"#));
    let reset = core.set_option("weechat.look.highlight", None).await.unwrap();
    assert_eq!(reset.value.as_deref(), Some(""));
    assert!(core.set_option("weechat.look.align_end_of_lines", Some("nowhere")).await.is_err());
    let e = core.set_option("weechat.look.align_end_of_lines", Some("prefix")).await.unwrap();
    assert_eq!(e.value.as_deref(), Some("prefix"));
    // Saved: weechat.conf has it.
    until("saved", || async { std::fs::read_to_string(wc.dir().join("weechat.conf")).unwrap_or_default().contains("align_end_of_lines = prefix") })
        .await;

    let help = core.option_help("weechat.look.align_end_of_lines").await.unwrap();
    assert_eq!(help.kind, "enum");
    assert_eq!(help.default.as_deref(), Some("\"message\""));
    assert!(!help.description.is_empty());
    assert!(core.option_help("weechat.look.x y").await.is_err());
}

/// Help asked for several options at once, while other commands print in the core buffer
/// (`/help trigger`: about 85 lines), comes back for each: one answer is read at a time, and
/// as far back as it started.
#[tokio::test(flavor = "multi_thread")]
async fn help_asked_at_once_beside_long_output_is_each_found() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let names = ["weechat.look.align_end_of_lines", "weechat.look.hotlist_sort", "weechat.look.buffer_time_format", "weechat.look.read_marker"];
    let flood = vec!["/help trigger".to_owned(); 2];
    let (helps, flooded, filters, ignores) = tokio::join!(
        futures_util::future::join_all(names.iter().map(|n| core.option_help(n))),
        // After the help is asked for, before it would have been read.
        async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            core.run_commands("core.weechat", &flood).await
        },
        core.filters(),
        core.ignores(),
    );
    flooded.unwrap();
    for (name, help) in names.iter().zip(helps) {
        let help = help.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!help.description.is_empty(), "{name}: {help:?}");
    }
    assert!(filters.unwrap().filters.is_empty());
    assert!(ignores.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn networks_are_added_edited_listed_joined_and_removed() {
    let Some(ergo) = tk::TestErgo::start() else { return };
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    assert!(core.networks().await.unwrap().is_empty());

    let form = IrcSetup {
        name: "ergo".into(),
        host: "127.0.0.1".into(),
        port: ergo.port,
        tls: false,
        nick: "admintest".into(),
        sign_in: SignIn::NickServ { password: "s3cret".into() },
        channels: vec!["#one".into()],
        autoconnect: false,
        logs: false,
    };
    assert!(!core.has_network("ergo").await.unwrap());
    core.run_commands("core.weechat", &setup_commands(&form, false).unwrap()).await.unwrap();
    until("the network listed", || async { core.networks().await.unwrap().len() == 1 }).await;
    let n = core.networks().await.unwrap().pop().unwrap();
    assert_eq!(n.name, "ergo");
    assert_eq!(n.addresses, [format!("127.0.0.1/{}", ergo.port)]);
    assert_eq!((n.tls, n.autoconnect, n.logs), (false, false, false));
    assert_eq!(n.nicks, ["admintest"]);
    assert_eq!(n.channels, ["#one"]);
    assert_eq!(n.sign_in, "nick_serv");
    // ergo has no server password: it would refuse the connection. Removed for the rest.
    core.run_commands("core.weechat", &["/unset irc.server.ergo.password".into()]).await.unwrap();
    until("no password", || async { core.networks().await.unwrap()[0].sign_in == "none" }).await;

    // Edited, keeping the sign-in.
    assert!(core.has_network("ergo").await.unwrap());
    let edit = IrcSetup { nick: "admintest2".into(), sign_in: SignIn::Keep, channels: vec!["#one".into(), "#two".into()], ..form.clone() };
    core.run_commands("core.weechat", &setup_commands(&edit, true).unwrap()).await.unwrap();
    until("edited", || async { core.networks().await.unwrap()[0].nicks == ["admintest2"] }).await;
    let n = core.networks().await.unwrap().pop().unwrap();
    assert_eq!(n.channels, ["#one", "#two"]);
    assert_eq!(n.sign_in, "none");

    // The edit connects it again; the channel added is joined then (as setup_irc does).
    core.join_when_connected("ergo", &edit.channels).await;
    until("joined #two", || async { core.has_buffer("irc.ergo.#two") }).await;

    core.join_channel("ergo", "three", None).await.unwrap();
    until("joined #three", || async { core.has_buffer("irc.ergo.#three") }).await;
    assert!(core.join_channel("ergo", "#a,#b", None).await.is_err());

    // The list: every channel, then filtered; sorted by users.
    let mut list = core.channel_list("ergo", "", false).await.unwrap();
    for _ in 0..100 {
        if !list.loading && list.channels.len() >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        list = core.channel_list("ergo", "", false).await.unwrap();
    }
    let names: Vec<&str> = list.channels.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"#one") && names.contains(&"#two") && names.contains(&"#three"), "{list:?}");
    assert!(list.channels.iter().all(|c| c.users >= 1));
    assert!(core.has_buffer("irc.list_ergo"));
    let filtered = core.channel_list("ergo", "thr", false).await.unwrap();
    assert_eq!(filtered.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["#three"], "{filtered:?}");
    assert_eq!(filtered.shown, 1);
    core.close_channel_list("ergo").await.unwrap();
    until("the list closed", || async { !core.has_buffer("irc.list_ergo") }).await;

    core.connect_network("ergo", false).await.unwrap();
    until("disconnected", || async { core.option_names("irc.server.ergo.").await.is_ok() && !server_connected(&wc) }).await;
    // Signing in with SASL, set while disconnected (ergo has no such account).
    core.run_commands(
        "core.weechat",
        &[
            "/secure set blether_ergo_sasl s3cret".into(),
            "/set irc.server.ergo.sasl_username \"acct\"".into(),
            "/set irc.server.ergo.sasl_password \"${sec.data.blether_ergo_sasl}\"".into(),
        ],
    )
    .await
    .unwrap();
    until("sasl", || async { core.networks().await.unwrap()[0].sign_in == "sasl" }).await;
    assert_eq!(core.networks().await.unwrap()[0].sasl_username, "acct");
    core.remove_network("ergo").await.unwrap();
    until("removed", || async { core.networks().await.unwrap().is_empty() }).await;
    assert!(!core.has_buffer("irc.server.ergo"));
    // Blether's secured data for it went with it.
    until("secure data removed", || async { !std::fs::read_to_string(wc.dir().join("sec.conf")).unwrap_or_default().contains("blether_ergo") }).await;
}

/// Whether WeeChat's server buffer has a nick (it has one while connected).
fn server_connected(wc: &tk::TestWeechat) -> bool {
    wc.get("/api/buffers/irc.server.ergo?lines=0")["local_variables"]["nick"].is_string()
}

/// A one-file HTTP server for the script repository: serves `files` (path → body) until the
/// test ends.
fn serve(files: Vec<(String, Vec<u8>)>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
            match files.iter().find(|(p, _)| *p == path) {
                Some((_, body)) => {
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(body);
                }
                None => {
                    let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn scripts_are_listed_installed_and_removed() {
    let Some(wc) = tk::Builder::default().script("lines.py").start() else { return };
    let script = b"import weechat\nweechat.register('hello', 'test', '1.0', 'MIT', 'says hello', '', '')\n".to_vec();
    let sha512 = hex::encode(sha2::Sha512::digest(&script));
    // The script first: the list names its address.
    let script_port = serve(vec![("/hello.py".into(), script.clone())]);
    // One element a line, as weechat.org writes it (WeeChat reads it line by line).
    let xml = [
        r#"<?xml version="1.0" encoding="utf-8"?>"#.to_owned(),
        "<plugins>".into(),
        r#"  <plugin id="1">"#.into(),
        "    <popularity>1</popularity>".into(),
        "    <name>hello</name>".into(),
        "    <version>1.0</version>".into(),
        format!("    <url>http://127.0.0.1:{script_port}/hello.py</url>"),
        "    <language>python</language>".into(),
        "    <license>MIT</license>".into(),
        "    <md5sum></md5sum>".into(),
        format!("    <sha512sum>{sha512}</sha512sum>"),
        "    <tags>test</tags>".into(),
        "    <desc_en>Says hello.</desc_en>".into(),
        "    <disabled></disabled>".into(),
        "    <requirements></requirements>".into(),
        "    <min_weechat>1.0</min_weechat>".into(),
        "    <max_weechat></max_weechat>".into(),
        "    <author>test</author>".into(),
        "    <mail>t</mail>".into(),
        "    <added>2025-01-01 00:00:00+00:00</added>".into(),
        "    <updated>2025-01-02 00:00:00+00:00</updated>".into(),
        "  </plugin>".into(),
        "</plugins>".into(),
    ]
    .join("\n");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(xml.as_bytes()).unwrap();
    let repo_port = serve(vec![("/plugins.xml.gz".into(), gz.finish().unwrap())]);
    let core = connected(&wc).await;

    let s = core.scripts().await.unwrap();
    assert!(s.loaded.iter().any(|sc| sc.name.starts_with("tk_lines")), "{s:?}");
    assert!(!s.downloads, "downloads are off until /script enable");

    core.run_commands("core.weechat", &[format!("/set script.scripts.url \"http://127.0.0.1:{repo_port}/plugins.xml.gz\"")]).await.unwrap();
    until("the url set", || async { core.scripts_url().await.is_ok_and(|u| u.contains(&repo_port.to_string())) }).await;
    core.enable_script_downloads().await.unwrap();
    until("downloads on", || async { core.scripts().await.unwrap().downloads }).await;

    core.script_action(ScriptAction::Install, "hello.py").await.unwrap();
    until("hello.py installed and loaded", || async {
        let s = core.scripts().await.unwrap();
        s.installed.iter().any(|n| n == "hello.py") && s.loaded.iter().any(|sc| sc.name.starts_with("hello"))
    })
    .await;
    core.script_action(ScriptAction::Unload, "hello.py").await.unwrap();
    until("unloaded", || async { !core.scripts().await.unwrap().loaded.iter().any(|sc| sc.name.starts_with("hello")) }).await;
    core.script_action(ScriptAction::Remove, "hello.py").await.unwrap();
    until("removed", || async { !core.scripts().await.unwrap().installed.iter().any(|n| n == "hello.py") }).await;
    assert!(core.script_action(ScriptAction::Install, "hello.py;/quit").await.is_err());
}
