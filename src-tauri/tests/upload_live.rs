//! The upload pipeline (pending file → strip → encrypt → upload → history → delete) against
//! a real Up1 server in podman.

use blether_lib::media::MediaCache;
use blether_lib::settings::{Prefs, UploadTarget};
use blether_lib::upload::Uploads;
use blether_net::Net;
use weechat_testkit::TestUp1;

#[tokio::test(flavor = "multi_thread")]
async fn paste_upload_remember_and_delete() {
    let Some(srv) = TestUp1::start() else {
        eprintln!("podman or the Up1 image unavailable: skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(dir.path().join("uploads.json"));
    let cache = MediaCache::default();
    let prefs = Prefs {
        upload_target: UploadTarget::Up1,
        upload_up1_server: srv.url.clone(),
        upload_up1_api_key: srv.api_key.clone(),
        ..Prefs::default()
    };
    // A PNG (sniffed from its bytes whatever the clipboard said) with a text chunk.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(b"not really a valid png body, but infer only needs the signature");
    let p = uploads.prepare(&cache, "/home/me/Screenshot from today.png", Some("application/octet-stream"), png.clone()).unwrap();
    assert_eq!((p.name.as_str(), p.mime.as_str(), p.size), ("Screenshot from today.png", "image/png", png.len()));
    let preview = p.preview.clone().expect("images get a thumbnail");
    assert!(preview.starts_with("blether-media://localhost/"));
    assert_eq!(cache.respond(preview.trim_start_matches("blether-media://localhost"), None).body(), &png);

    // Its metadata cannot be removed: refused while that is asked for, and still waiting.
    let err = uploads.start(&cache, &p.id, &prefs).await.unwrap_err();
    assert!(err.contains("could not be read"), "{err}");
    let as_is = Prefs { upload_strip_metadata: false, ..prefs.clone() };
    let t0 = std::time::Instant::now();
    let done = uploads.start(&cache, &p.id, &as_is).await.unwrap();
    let server = up1::Server::new(&srv.url, &srv.api_key).unwrap();
    let seed = server.seed_of(&done.link).expect("a link to the configured server");
    let file = up1::decrypt(seed, &server.download(&Net::trusted().client(), seed).await.unwrap()).unwrap();
    assert_eq!((file.mime.as_str(), file.name.as_str()), ("image/png", "upload.png"), "name hidden by default");
    assert_eq!(file.data, png, "sent as it is with stripping off");
    assert!(cache.get(&format!("upload-{}", p.id)).is_none(), "thumbnail released");

    let history = uploads.history();
    assert_eq!(history.len(), 1);
    assert_eq!((history[0].ident.as_str(), history[0].name.as_str()), (done.ident.as_str(), "Screenshot from today.png"));

    // A second upload waits for the polite interval.
    let q = uploads.prepare(&cache, "b.txt", Some("text/plain"), b"hello".to_vec()).unwrap();
    let named = Prefs { upload_hide_name: false, upload_history: false, ..prefs.clone() };
    let done2 = uploads.start(&cache, &q.id, &named).await.unwrap();
    assert!(t0.elapsed() >= blether_lib::upload::INTERVAL, "rate limited");
    let seed2 = server.seed_of(&done2.link).unwrap();
    let file2 = up1::decrypt(seed2, &server.download(&Net::trusted().client(), seed2).await.unwrap()).unwrap();
    assert_eq!((file2.mime.as_str(), file2.name.as_str(), file2.data.as_slice()), ("text/plain", "b.txt", &b"hello"[..]));
    assert_eq!(uploads.history().len(), 1, "history off: not remembered");

    // The shares list's delete link works by itself (as opened in a browser)…
    let link = uploads.shares()[0].delete_link.clone().expect("a delete link");
    Net::trusted().client().get(&link).send().await.unwrap();
    assert!(matches!(server.download(&Net::trusted().client(), seed).await, Err(up1::Error::NotFound)));
    // …and Delete now after it still forgets the upload (already gone counts as deleted).
    uploads.delete(&done.ident).await.unwrap();
    assert!(uploads.history().is_empty());

    // Too large: refused while preparing.
    assert!(uploads.prepare(&cache, "big.bin", None, vec![0; up1::MAX_BYTES + 1]).is_err());
}
