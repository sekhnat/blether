//! Against a real Up1 server (Up1's Node server in podman, loopback only) and, with
//! `BLETHER_NET_TESTS=1`, against share.riseup.net itself.

use blether_net::Net;
use up1::{Error, Server};
use weechat_testkit::TestUp1;

/// A real (small) PNG.
fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend((0..1000u32).map(|i| (i * 7) as u8));
    v
}

#[tokio::test]
async fn upload_download_delete_against_up1() {
    let Some(srv) = TestUp1::start() else {
        eprintln!("podman or the Up1 image unavailable: skipping");
        return;
    };
    let net = Net::trusted();
    let server = Server::new(&srv.url, &srv.api_key).unwrap();
    let file = png();
    let enc = up1::encrypt(&file, "image/png", "upload.png").unwrap();
    let delkey = server.upload(&net.client(), &enc).await.unwrap();
    assert_eq!(delkey.len(), 64, "{delkey}");

    let link = server.link(&enc.seed);
    let seed = server.seed_of(&link).unwrap();
    let got = up1::decrypt(seed, &server.download(&net.client(), seed).await.unwrap()).unwrap();
    assert_eq!((got.mime.as_str(), got.name.as_str(), &got.data), ("image/png", "upload.png", &file));

    // The same ident again is refused by the server (sent as HTTP 200 + JSON).
    match server.upload(&net.client(), &enc).await {
        Err(Error::Server { code: 4, .. }) => {}
        other => panic!("expected 'ident taken': {other:?}"),
    }
    // A wrong delete key is refused; the right one deletes.
    assert!(matches!(server.delete(&net.client(), &enc.ident, &"0".repeat(64)).await, Err(Error::Server { code: 10, .. })));
    server.delete(&net.client(), &enc.ident, &delkey).await.unwrap();
    assert!(matches!(server.download(&net.client(), seed).await, Err(Error::NotFound)));

    // Wrong API key.
    let wrong = Server::new(&srv.url, "not-the-key").unwrap();
    let enc2 = up1::encrypt(&file, "image/png", "x.png").unwrap();
    match wrong.upload(&net.client(), &enc2).await {
        Err(Error::Server { code: 2, .. }) => {}
        other => panic!("expected 'API key doesn't match': {other:?}"),
    }

    // Too large: refused before anything is sent (the server would silently truncate it).
    let before = srv.stored_files();
    let big = up1::Encrypted { seed: enc2.seed.clone(), ident: "a".repeat(22), data: vec![0; up1::MAX_BYTES + 10_000].into() };
    assert!(matches!(server.upload(&net.client(), &big).await, Err(Error::TooLarge)));
    assert_eq!(srv.stored_files(), before, "nothing reached the server");
}

/// One real upload to share.riseup.net, downloaded, decrypted, then deleted at once.
#[tokio::test]
async fn riseup_round_trip() {
    if std::env::var("BLETHER_NET_TESTS").as_deref() != Ok("1") {
        return;
    }
    let net = Net::trusted();
    let server = Server::riseup();
    let file = png();
    let enc = up1::encrypt(&file, "image/png", "upload.png").unwrap();
    let delkey = server.upload(&net.client(), &enc).await.unwrap();
    let got = up1::decrypt(&enc.seed, &server.download(&net.client(), &enc.seed).await.unwrap()).unwrap();
    assert_eq!(got.data, file);
    server.delete(&net.client(), &enc.ident, &delkey).await.unwrap();
    assert!(matches!(server.download(&net.client(), &enc.seed).await, Err(Error::NotFound)));
    eprintln!("share.riseup.net: uploaded, downloaded, decrypted and deleted {}", enc.ident);
}
