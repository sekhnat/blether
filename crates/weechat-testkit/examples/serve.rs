//! Serve a throwaway weechat-headless (and optionally a private sshd) to other test
//! runners, e.g. the WebDriver e2e: prints one JSON line describing the instance, then
//! reads control lines on stdin until EOF (which kills everything).
//!
//!   cargo run -p weechat-testkit --example serve -- [--tls] [--totp SECRET] [--sshd]
//!       [--ssh-passphrase PASS]
//!       [--proxy /weechat] [--script lines.py] [--command '/buffer add x']...
//!
//! `--ssh-passphrase PASS` (implies `--sshd`) encrypts the sshd's client key.
//! `--proxy PATH` also starts a real nginx (podman) publishing the relay under PATH.
//! `--socks` also starts a SOCKS5 proxy (OpenSSH's `ssh -D`) to reach it through.
//!
//! stdin: `command <cmd>` · `input <buffer> <cmd>` · `restart` · `kill` · `term` (SIGTERM, so
//! WeeChat quits as on `/quit`) — each answered by `ok`;
//! `get <path>` (e.g. `get /api/hotlist`) — answered by `ok <json>`;
//! `authorize <public key line>` lets another key sign in to the sshd — answered by `ok`;
//! `lock <passphrase>` encrypts WeeChat's secured data and restarts it without the
//! passphrase — answered by `ok`.

use std::io::{BufRead, Write};

use serde_json::json;
use weechat_testkit::{Builder, TestNginx, TestSocks, TestSshd};

fn main() {
    let mut b = Builder::default();
    let mut want_sshd = false;
    let mut ssh_passphrase = String::new();
    let mut proxy_path = None;
    let mut want_socks = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--tls" => b = b.tls(),
            "--totp" => b = b.totp_secret(&args.next().expect("--totp SECRET")),
            "--script" => b = b.script(&args.next().expect("--script NAME")),
            "--command" => b = b.command(args.next().expect("--command CMD")),
            "--sshd" => want_sshd = true,
            "--ssh-passphrase" => {
                want_sshd = true;
                ssh_passphrase = args.next().expect("--ssh-passphrase PASS");
            }
            "--proxy" => proxy_path = Some(args.next().expect("--proxy PATH")),
            "--socks" => want_socks = true,
            other => panic!("unknown argument {other}"),
        }
    }
    let mut wc = b.start().expect("weechat-headless not available");
    let sshd = if want_sshd { Some(TestSshd::start_with_passphrase(&ssh_passphrase).expect("OpenSSH not available")) } else { None };
    let proxy = proxy_path.as_deref().map(|p| (p, TestNginx::start(wc.port, p).expect("podman/nginx not available")));
    let socks = if want_socks { Some(TestSocks::start().expect("OpenSSH not available")) } else { None };
    let info = json!({
        "socks": socks.as_ref().map(|s| s.url("socks5h")),
        "url": wc.url(),
        "tls_url": wc.tls_url(),
        "socket": wc.socket,
        "dir": wc.dir(),
        "password": wc.password(),
        "pid": wc.pid(),
        "proxy": proxy.as_ref().map(|(path, n)| json!({
            "url": format!("http://127.0.0.1:{}/{}", n.port, path.trim_matches('/')),
            "tls_url": format!("https://localhost:{}/{}", n.tls_port, path.trim_matches('/')),
            "fingerprint": n.fingerprint,
        })),
        "sshd": sshd.as_ref().map(|s| json!({
            "destination": s.destination(),
            "port": s.port,
            "options": s.client_options(),
            "host_key": s.host_key_fingerprint(),
        })),
    });
    let mut out = std::io::stdout().lock();
    writeln!(out, "{info}").unwrap();
    out.flush().unwrap();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let (cmd, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
        match cmd {
            "command" => wc.command(rest),
            "input" => {
                let (buffer, c) = rest.split_once(' ').expect("input <buffer> <cmd>");
                wc.input(buffer, c);
            }
            "get" => {
                writeln!(out, "ok {}", wc.get(rest)).unwrap();
                out.flush().unwrap();
                continue;
            }
            "authorize" => sshd.as_ref().expect("authorize needs --sshd").authorize(rest),
            "restart" => wc.restart(),
            "lock" => wc.lock_secured_data(rest, "e2e-secret"),
            "kill" => wc.kill(),
            // SIGTERM: WeeChat runs /quit (weechat.signal.sigterm), as on `systemctl stop`.
            "term" => {
                let _ = std::process::Command::new("kill").args(["-TERM", &wc.pid().to_string()]).status();
            }
            "" => continue,
            other => panic!("unknown control command {other}"),
        }
        writeln!(out, "ok").unwrap();
        out.flush().unwrap();
    }
}
