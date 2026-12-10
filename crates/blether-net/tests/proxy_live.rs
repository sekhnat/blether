//! G23: with a proxy set, every client's requests go through it (a real tinyproxy), and
//! directly again once it is unset.

use blether_net::{Net, set_proxy};
use weechat_testkit as tk;

#[tokio::test(flavor = "multi_thread")]
async fn requests_follow_the_proxy_that_is_set() {
    let Some(wc) = tk::start() else { return };
    let Some(proxy) = tk::TestHttpProxy::start() else { return };
    let net = Net::trusted();
    let url = format!("{}/api/version", wc.url());
    let marker = format!("127.0.0.1:{}", wc.port);

    // Any answer from the relay (it wants a password) shows the request arrived.
    net.get(&url).unwrap().send().await.unwrap();
    assert!(!proxy.log().contains(&marker), "direct before a proxy is set");

    set_proxy(Some(proxy.url()));
    let status = net.get(&url).unwrap().send().await.unwrap().status();
    assert_eq!(status, 401, "the relay answered through the proxy");
    assert!(proxy.log().contains(&marker), "tinyproxy log: {}", proxy.log());
    // A client made later uses it too.
    Net::trusted().get(&url).unwrap().send().await.unwrap();

    set_proxy(Some("socks5h://127.0.0.1:9".into()));
    assert!(net.get(&url).unwrap().send().await.is_err(), "a dead proxy is never bypassed");
    set_proxy(None);
    net.get(&url).unwrap().send().await.unwrap();
}
