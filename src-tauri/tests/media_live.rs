//! The media proxy against a local HTTP server serving real media files (and misbehaving
//! on purpose), with the private-address guard on except for that server's exact address,
//! plus Up1 previews against a real Up1 server.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use blether_lib::media::{Media, MediaCache, Preview};
use blether_net::{Net, Policy};
use tauri::http::StatusCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/media").join(name)).unwrap()
}

/// A tiny HTTP/1.1 server: one request per connection.
async fn serve(other: SocketAddr) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut tmp).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let mut headers = [httparse::EMPTY_HEADER; 32];
                let mut req = httparse::Request::new(&mut headers);
                req.parse(&buf).unwrap();
                let path = req.path.unwrap().to_owned();
                let range = req
                    .headers
                    .iter()
                    .find(|h| h.name.eq_ignore_ascii_case("range"))
                    .map(|h| String::from_utf8_lossy(h.value).into_owned());
                let resp = route(&path, range.as_deref(), other);
                let _ = sock.write_all(&resp).await;
            });
        }
    });
    addr
}

fn response(status: &str, headers: &[(&str, String)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len()).into_bytes();
    for (k, v) in headers {
        out.extend(format!("{k}: {v}\r\n").into_bytes());
    }
    out.extend(b"\r\n");
    out.extend_from_slice(body);
    out
}

fn file(mime: &str, body: &[u8], range: Option<&str>) -> Vec<u8> {
    if let Some(r) = range.and_then(|r| r.strip_prefix("bytes=")) {
        let (a, b) = r.split_once('-').unwrap();
        let a: usize = a.parse().unwrap();
        let b = b.parse::<usize>().map_or(body.len() - 1, |b| b.min(body.len() - 1));
        return response(
            "206 Partial Content",
            &[("Content-Type", mime.into()), ("Content-Range", format!("bytes {a}-{b}/{}", body.len()))],
            &body[a..=b],
        );
    }
    response("200 OK", &[("Content-Type", mime.into())], body)
}

fn route(path: &str, range: Option<&str>, other: SocketAddr) -> Vec<u8> {
    match path {
        "/a.png" => file("image/png", &fixture("a.png"), range),
        "/a.jpg" => file("image/jpeg", &fixture("a.jpg"), range),
        "/a.gif" => file("image/gif", &fixture("a.gif"), range),
        "/a.mp4" => file("video/mp4", &fixture("a.mp4"), range),
        "/a.opus" => file("audio/ogg", &fixture("a.opus"), range),
        "/mislabelled.png" => file("image/png", &fixture("a.jpg"), range),
        "/fake.png" => file("image/png", b"<html>not an image</html>", range),
        "/big.png" => {
            let mut b = fixture("a.png");
            b.resize(3_000_000, 0);
            file("image/png", &b, range)
        }
        "/big.mp4" => {
            let mut b = fixture("a.mp4");
            b.resize(3_000_000, 0);
            file("video/mp4", &b, range)
        }
        "/loop" => response("302 Found", &[("Location", "/loop".into())], b""),
        "/to-private" => response("302 Found", &[("Location", format!("http://{other}/a.png"))], b""),
        "/meteogram.svg" => file("image/svg+xml", br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#, range),
        _ => response("404 Not Found", &[], b"no"),
    }
}

fn media_for(allowed: SocketAddr) -> Media {
    Media::new(Arc::new(MediaCache::default()), Net::new(Policy { block_private: true, allow: vec![allowed] }))
}

const MB: u64 = 1_000_000;

async fn body_of(media: &Media, p: &Preview, range: Option<&str>) -> (StatusCode, Vec<u8>) {
    let src = p.src.as_deref().unwrap();
    let path = src.strip_prefix("blether-media://localhost").unwrap();
    let r = media.respond(path, range);
    (r.status(), r.body().clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn previews_from_a_local_server() {
    // A second server the guard does not allow (another loopback port).
    let other = serve("127.0.0.1:1".parse().unwrap()).await;
    let addr = serve(other).await;
    let media = media_for(addr);
    let own = up1::Server::riseup();
    let u = |p: &str| format!("http://{addr}{p}");

    for (name, mime, w, h) in [("/a.png", "image/png", 120, 80), ("/a.jpg", "image/jpeg", 120, 80), ("/a.gif", "image/gif", 40, 30)] {
        let p = media.preview("image", &u(name), 10 * MB, &own).await.unwrap();
        assert_eq!((p.kind, p.mime.as_str(), p.width, p.height), ("image", mime, Some(w), Some(h)), "{name}");
        assert!(p.src.as_deref().unwrap().starts_with("blether-media://localhost/"));
        let (status, body) = body_of(&media, &p, None).await;
        assert_eq!((status, body), (StatusCode::OK, fixture(&name[1..])));
    }
    // Type from the bytes, not the header.
    let p = media.preview("image", &u("/mislabelled.png"), 10 * MB, &own).await.unwrap();
    assert_eq!(p.mime, "image/jpeg");
    assert_eq!(media.preview("image", &u("/fake.png"), 10 * MB, &own).await.unwrap_err(), "not an image");
    let svg = media.preview("image", &u("/meteogram.svg"), 10 * MB, &own).await.unwrap();
    assert_eq!(svg.mime, "image/svg+xml");

    // Audio and video: downloaded within the limit, handed to the page as bytes (blob:).
    let opus = media.preview("audio", &u("/a.opus"), 10 * MB, &own).await.unwrap();
    assert_eq!((opus.kind, opus.mime.as_str(), opus.bytes), ("audio", "audio/ogg", Some(fixture("a.opus").len() as u64)));
    let (mime, bytes) = media.bytes(opus.src.as_deref().unwrap()).unwrap();
    assert_eq!((mime.as_str(), bytes.as_slice()), ("audio/ogg", fixture("a.opus").as_slice()));
    let (status, part) = body_of(&media, &opus, Some("bytes=0-99")).await;
    assert_eq!((status, part.as_slice()), (StatusCode::PARTIAL_CONTENT, &fixture("a.opus")[..100]));
    let mp4 = media.preview("video", &u("/a.mp4"), 10 * MB, &own).await.unwrap();
    assert_eq!((mp4.kind, mp4.mime.as_str()), ("video", "video/mp4"));
    assert!(media.preview("video", &u("/a.opus"), 10 * MB, &own).await.unwrap_err().starts_with("not video"));
    assert!(media.bytes("blether-media://localhost/nope").is_none());

    // Size limit.
    assert!(media.preview("image", &u("/big.png"), MB, &own).await.unwrap_err().starts_with("larger than 1 MB"));
    assert!(media.preview("video", &u("/big.mp4"), MB, &own).await.unwrap_err().starts_with("larger than 1 MB"));

    // Redirect loops, redirects to addresses not allowed, private addresses.
    let e = media.preview("image", &u("/loop"), 10 * MB, &own).await.unwrap_err();
    assert!(e.contains("redirect"), "{e}");
    let e = media.preview("image", &u("/to-private"), 10 * MB, &own).await.unwrap_err();
    assert!(e.contains("not a public address"), "{e}");
    let e = media.preview("image", &format!("http://{other}/a.png"), 10 * MB, &own).await.unwrap_err();
    assert!(e.contains("not a public address"), "{e}");
    for url in ["http://10.0.0.1/a.png", "http://169.254.169.254/latest/meta-data", "http://localhost/a.png", "file:///etc/passwd"] {
        assert!(media.preview("image", url, 10 * MB, &own).await.is_err(), "{url}");
    }
    assert_eq!(media.respond("/unknown", None).status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn up1_links_are_decrypted_and_previewed() {
    let Some(srv) = weechat_testkit::TestUp1::start() else {
        eprintln!("podman or the Up1 image unavailable: skipping");
        return;
    };
    let net = Net::trusted();
    let own = up1::Server::new(&srv.url, &srv.api_key).unwrap();
    let media = Media::new(Arc::new(MediaCache::default()), Net::guarded());
    let upload = |data: Vec<u8>, mime: &'static str, name: &'static str| {
        let (own, net) = (own.clone(), net.clone());
        async move {
            let enc = up1::encrypt(&data, mime, name).unwrap();
            own.upload(&net.client(), &enc).await.unwrap();
            own.link(&enc.seed)
        }
    };
    let png = upload(fixture("a.png"), "image/png", "upload.png").await;
    let p = media.preview("up1", &png, 10 * MB, &own).await.unwrap();
    assert_eq!((p.kind, p.mime.as_str(), p.width, p.height, p.name.as_deref()), ("image", "image/png", Some(120), Some(80), Some("upload.png")));
    assert_eq!(body_of(&media, &p, None).await.1, fixture("a.png"));

    let opus = upload(fixture("a.opus"), "audio/ogg", "a.opus").await;
    let p = media.preview("up1", &opus, 10 * MB, &own).await.unwrap();
    assert_eq!((p.kind, p.mime.as_str()), ("audio", "audio/ogg"));
    assert_eq!(body_of(&media, &p, Some("bytes=0-9")).await.1, fixture("a.opus")[..10]);

    let txt = upload(b"line 1\nline 2\n".to_vec(), "text/plain", "notes.txt").await;
    let p = media.preview("up1", &txt, 10 * MB, &own).await.unwrap();
    assert_eq!((p.kind, p.files[0].name.as_str(), p.files[0].text.as_str()), ("text", "notes.txt", "line 1\nline 2"));

    // The guarded client would refuse this loopback server; it is the configured one, so
    // it is allowed. A link to an unknown server is not previewed at all.
    let other = up1::Server::new("http://127.0.0.1:9/", "x").unwrap();
    assert!(media.preview("up1", &png, 10 * MB, &other).await.is_err());
    // Deleted or expired.
    let gone = format!("{}#{}", srv.url, "A".repeat(22));
    assert_eq!(media.preview("up1", &gone, 10 * MB, &own).await.unwrap_err(), "expired or deleted");
}
