//! Several connections at once ([`Connections`]) against two real weechat-headless: each
//! connection's events are told apart, its buffers get ids of their own, and closing one
//! leaves the other as it was.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_lib::connections::{Connections, Hub};
use blether_lib::core::{Alert, ConnState, Status, UiEvent};
use blether_lib::settings::{Prefs, Profile, Target};
use weechat_api::{BufferId, Credentials};
use weechat_model::{Delta, Hotlist};
use weechat_testkit as tk;

/// What the window layer would get: each event with its connection.
#[derive(Default)]
struct Page {
    events: Mutex<Vec<(Option<String>, UiEvent)>>,
    unread: Mutex<Hotlist>,
}

impl Hub for Page {
    fn send(&self, profile_id: Option<&str>, event: UiEvent) {
        self.events.lock().unwrap().push((profile_id.map(str::to_owned), event));
    }
    fn alert(&self, _alert: Alert) {}
    fn unread_changed(&self, total: Hotlist) {
        *self.unread.lock().unwrap() = total;
    }
}

impl Page {
    /// Wait for `f` to give something (it reads the events through the page, not the slice
    /// alone: the events are not locked while it runs).
    async fn wait<T>(&self, what: &str, mut f: impl FnMut(&[(Option<String>, UiEvent)]) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            let events = self.events.lock().unwrap().clone();
            if let Some(v) = f(&events) {
                return v;
            }
            assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The last status a connection sent.
    fn status(&self, profile: &str) -> Option<Status> {
        self.events.lock().unwrap().iter().rev().find_map(|(p, e)| match e {
            UiEvent::Status { status } if p.as_deref() == Some(profile) => Some(status.clone()),
            _ => None,
        })
    }

    /// A connection's buffer by full name, with the id the page knows it by.
    async fn buffer(&self, profile: &str, name: &str) -> BufferId {
        self.wait(&format!("{profile}'s {name}"), |evs| {
            evs.iter().rev().find_map(|(p, e)| match e {
                UiEvent::Deltas { deltas } if p.as_deref() == Some(profile) => deltas.iter().rev().find_map(|d| match d {
                    Delta::Reset { buffers, .. } => buffers.iter().find(|b| b.meta.name == name).map(|b| b.meta.id),
                    Delta::BufferOpened { buffer } if buffer.meta.name == name => Some(buffer.meta.id),
                    _ => None,
                }),
                _ => None,
            })
        })
        .await
    }

    /// Whether a connection sent a line with this text in a buffer (page id).
    fn has_line(&self, profile: &str, buffer: BufferId, text: &str) -> bool {
        self.events.lock().unwrap().iter().any(|(p, e)| match e {
            UiEvent::Deltas { deltas } if p.as_deref() == Some(profile) => deltas.iter().any(|d| {
                matches!(d, Delta::LineAdded { buffer_id, line } if *buffer_id == buffer && line.plain_text().contains(text))
            }),
            _ => false,
        })
    }
}

fn profile(id: &str, wc: &tk::TestWeechat) -> Profile {
    Profile {
        id: id.into(),
        name: id.into(),
        target: Target::Unix { path: wc.socket.display().to_string() },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_weechats_at_once_stay_apart() {
    let Some(a) = tk::Builder::default().command("/buffer add only_a").start() else { return };
    let Some(b) = tk::Builder::default().command("/buffer add only_b").start() else { return };
    let page = Arc::new(Page::default());
    let conns = Connections::new(page.clone(), Prefs::default());
    for (id, wc) in [("a", &a), ("b", &b)] {
        conns.open(id).connect(&profile(id, wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    }
    for id in ["a", "b"] {
        page.wait(&format!("{id} connected"), |_| page.status(id).filter(|s| s.state == ConnState::Connected)).await;
    }
    assert_eq!(conns.ids(), ["a", "b"]);

    // Each WeeChat's buffers come tagged with their connection, under ids of their own.
    let core_a = page.buffer("a", "core.weechat").await;
    let core_b = page.buffer("b", "core.weechat").await;
    let only_a = page.buffer("a", "core.only_a").await;
    let only_b = page.buffer("b", "core.only_b").await;
    assert_ne!(core_a, core_b, "two core buffers, two ids");
    assert_eq!((conns.profile_of(only_a).as_deref(), conns.profile_of(only_b).as_deref()), (Some("a"), Some("b")));
    page.wait("no buffer of b under a", |evs| {
        let crossed = evs.iter().any(|(p, e)| {
            p.as_deref() == Some("a")
                && matches!(e, UiEvent::Deltas { deltas } if deltas.iter().any(|d| matches!(d, Delta::BufferOpened { buffer } if buffer.meta.name == "core.only_b")))
        });
        (!crossed).then_some(())
    })
    .await;

    // Input by page id goes to the WeeChat of the buffer.
    conns.send_input(only_b, "/print -buffer core.only_b sent to b").await.unwrap();
    page.wait("b's line", |_| page.has_line("b", only_b, "sent to b").then_some(())).await;
    conns.send_input(core_a, "/print -buffer core.only_a sent to a").await.unwrap();
    page.wait("a's line", |_| page.has_line("a", only_a, "sent to a").then_some(())).await;
    assert!(!page.has_line("a", only_a, "sent to b") && !page.has_line("b", only_b, "sent to a"));

    // Unread lines add up across connections; the buffer shown in one is read there only.
    conns.set_view(Some(core_a), None, true).await;
    a.command("/print -buffer core.only_a -tags notify_message,nick_x x one for a");
    b.command("/print -buffer core.only_b -tags notify_message,nick_y y one for b");
    b.command("/print -buffer core.only_b -tags notify_message,nick_y y two for b");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while page.unread.lock().unwrap().counts[1] != 3 {
        assert!(tokio::time::Instant::now() < deadline, "total unread: {:?}", page.unread.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // A search over buffers of both finds each one's lines, under the page's ids.
    let found = conns
        .search(vec![only_a, only_b], blether_lib::core::SearchQuery { text: "for".into(), ..Default::default() })
        .await
        .unwrap();
    let mut where_found: Vec<BufferId> = found.hits.iter().map(|h| h.buffer_id).collect();
    where_found.sort();
    where_found.dedup();
    let mut expected = vec![only_a, only_b];
    expected.sort();
    assert_eq!(where_found, expected);

    // Closing one: the page is told it is gone, its unread lines leave the total, and the
    // other connection carries on.
    conns.close("a").await;
    assert_eq!(conns.ids(), ["b"]);
    page.wait("a closed", |_| page.status("a").filter(|s| s.state == ConnState::Idle && s.profile_id.is_none())).await;
    assert_eq!(page.unread.lock().unwrap().counts[1], 2);
    assert!(conns.resolve(only_a).is_err(), "a's buffers are forgotten");
    conns.send_input(only_b, "/print -buffer core.only_b still here").await.unwrap();
    page.wait("b still connected", |_| page.has_line("b", only_b, "still here").then_some(())).await;
    assert_eq!(page.status("b").map(|s| s.state), Some(ConnState::Connected));
}
