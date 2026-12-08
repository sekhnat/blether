//! The installed Flatpak runs host programs: SSH tunnels and a managed WeeChat under systemd,
//! started from inside the app's real sandbox with `flatpak-spawn --host`.
//!
//! Opt-in, for CI: `BLETHER_FLATPAK_APP=io.github.sekhnat.Blether cargo test -p weechat-local
//! --test flatpak`. The test starts a WeeChat and an sshd on the host, then runs this same
//! test binary inside the app's sandbox (`flatpak run --command=<this binary>`), where
//! [`inside_the_sandbox`] uses them through `weechat_local`. Afterwards it checks on the host
//! that nothing was left running.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use weechat_api::{Colors, Connection, Credentials, Endpoint, HashAlgo, http};
use weechat_local::headless::{self, Managed};
use weechat_local::host;
use weechat_local::ssh::{self, RemoteTarget, Tunnel, TunnelConfig};
use weechat_testkit as tk;

const TUNNELS: [&str; 2] = ["flatpak-probe-close", "flatpak-probe-drop"];

#[tokio::test(flavor = "multi_thread")]
async fn host_programs_work_from_the_flatpak_sandbox() {
    let Some(app) = std::env::var("BLETHER_FLATPAK_APP").ok().filter(|s| !s.is_empty()) else {
        eprintln!("SKIP: set BLETHER_FLATPAK_APP=<app id> to test an installed Flatpak (CI does)");
        return;
    };
    let wc = tk::start().expect("weechat-headless is needed on the host");
    let sshd = tk::TestSshd::start().expect("OpenSSH (sshd and ssh) is needed on the host");
    let exe = std::env::current_exe().unwrap();
    let unit = format!("blether-flatpak-test-{}", std::process::id());
    let env = [
        ("PROBE_SSH_DEST", sshd.destination()),
        ("PROBE_SSH_PORT", sshd.port.to_string()),
        ("PROBE_SSH_OPTIONS", sshd.client_options().join("\n")),
        ("PROBE_REMOTE", wc.socket.display().to_string()),
        ("PROBE_PASSWORD", tk::PASSWORD.to_owned()),
        ("PROBE_UNIT", unit.clone()),
        ("PROBE_HOST_DATA", weechat_local::host_data_home().display().to_string()),
        ("PROBE_HOST_CONFIG", weechat_local::host_config_home().display().to_string()),
    ];
    let mut cmd = Command::new("flatpak");
    cmd.arg("run").arg(format!("--filesystem={}:ro", exe.parent().unwrap().display()));
    for (k, v) in &env {
        cmd.arg(format!("--env={k}={v}"));
    }
    let out = cmd
        .arg(format!("--command={}", exe.display()))
        .arg(&app)
        .args(["--exact", "inside_the_sandbox", "--ignored", "--nocapture", "--test-threads=1"])
        .output()
        .expect("flatpak is needed");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    println!("--- inside the sandbox ---\n{stdout}\n{stderr}--- end ---");
    assert!(out.status.success(), "the test inside the sandbox failed ({})\nsshd log:\n{}", out.status, sshd.log());
    assert!(stdout.contains("test inside_the_sandbox ... ok"), "the test did not run inside the sandbox");

    // The tunnels' ssh processes ran on the host, and are gone: closed, and dropped.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = host_processes_mentioning(&TUNNELS);
        if left.is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "ssh processes left running on the host: {left:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
    // The managed WeeChat ran as a host user unit and was cleaned up.
    assert!(sshd.log().contains("Accepted publickey"), "{}", sshd.log());
    let active = Command::new("systemctl").args(["--user", "is-active", "--quiet", &unit]).status().unwrap();
    assert!(!active.success(), "{unit} is still running");
    let managed = Managed::new(managed_dir(&weechat_local::host_data_home(), &unit), unit);
    assert!(!managed.unit_path().exists() && !managed.dir.exists());
}

/// Run inside the sandbox by [`host_programs_work_from_the_flatpak_sandbox`].
#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs inside the Flatpak, started by host_programs_work_from_the_flatpak_sandbox"]
async fn inside_the_sandbox() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    assert!(host::in_flatpak(), "not inside a Flatpak");

    // Paths that host programs and the sandbox both use.
    let id = var("FLATPAK_ID");
    let runtime = weechat_local::runtime_dir();
    assert!(runtime.ends_with(Path::new("app").join(&id)), "{}", runtime.display());
    assert_eq!(weechat_local::host_data_home(), PathBuf::from(var("PROBE_HOST_DATA")));
    assert_eq!(weechat_local::host_config_home(), PathBuf::from(var("PROBE_HOST_CONFIG")));
    assert_eq!(Managed::default_location().dir, weechat_local::host_data_home().join("blether/weechat"));
    assert!(ssh::local_socket_for("x").starts_with(&runtime));

    // Host programs are found and run.
    let ssh_path = headless::which("ssh").await.expect("host ssh");
    assert!(ssh_path.is_absolute(), "{}", ssh_path.display());
    let version = headless::installed_version().await.expect("host weechat-headless");
    println!("host: {} and {version}", ssh_path.display());

    // SSH tunnels through the host's ssh: one closed, one dropped.
    let password = var("PROBE_PASSWORD");
    let config = |name: &str| TunnelConfig {
        destination: var("PROBE_SSH_DEST"),
        port: Some(var("PROBE_SSH_PORT").parse().unwrap()),
        remote: RemoteTarget::Unix(var("PROBE_REMOTE")),
        local_socket: ssh::local_socket_for(name),
        options: var("PROBE_SSH_OPTIONS").lines().map(str::to_owned).collect(),
    };
    let tunnel = Tunnel::open(&config(TUNNELS[0])).await.unwrap();
    assert_core_buffer(&tunnel.local_socket, &password).await;
    tunnel.close().await;
    let mut tunnel = Tunnel::open(&config(TUNNELS[1])).await.unwrap();
    assert_core_buffer(&tunnel.local_socket, &password).await;
    assert!(tunnel.is_alive());
    drop(tunnel);

    // A managed WeeChat: provisioned with the host's weechat-headless, run by the host's
    // systemd from a unit file in the host's config directory.
    let unit = var("PROBE_UNIT");
    let m = Managed::new(managed_dir(&weechat_local::host_data_home(), &unit), unit);
    let password = "flatpak test password";
    m.provision(password).await.unwrap();
    let unit_file = m.install_unit().await.unwrap();
    assert!(unit_file.starts_with(weechat_local::host_config_home()), "{}", unit_file.display());
    m.start().await.unwrap();
    let ready = m.wait_ready(Duration::from_secs(20)).await;
    let active = m.is_active().await;
    let reached = if ready.is_ok() { Some(assert_core_buffer_result(&m.socket_path(), password).await) } else { None };
    m.stop().await.unwrap();
    let stopped = !m.is_active().await;
    let _ = std::fs::remove_file(&unit_file);
    let _ = host::command("systemctl").args(["--user", "daemon-reload"]).status().await;
    let _ = std::fs::remove_dir_all(&m.dir);
    ready.unwrap();
    assert!(active, "the unit was not active");
    reached.unwrap().unwrap();
    assert!(stopped, "the unit did not stop");
}

fn managed_dir(data: &Path, unit: &str) -> PathBuf {
    data.join("blether").join(unit)
}

async fn assert_core_buffer(socket: &Path, password: &str) {
    assert_core_buffer_result(socket, password).await.unwrap();
}

async fn assert_core_buffer_result(socket: &Path, password: &str) -> Result<(), String> {
    let ep = Endpoint::Unix { path: socket.to_owned() };
    let params = http::handshake(&ep, &HashAlgo::ALL).await.map_err(|e| e.to_string())?;
    let (conn, _rx) = Connection::connect(&ep, &params, &Credentials::new(password)).await.map_err(|e| e.to_string())?;
    let buffers = conn.buffers(0, false, Colors::Strip).await.map_err(|e| e.to_string())?;
    buffers.iter().any(|b| b.name == "core.weechat").then_some(()).ok_or_else(|| "no core.weechat buffer".into())
}

/// Host processes whose command line mentions any of `needles`.
fn host_processes_mentioning(needles: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else { continue };
        let cmdline = String::from_utf8_lossy(&cmdline).replace('\0', " ");
        if needles.iter().any(|n| cmdline.contains(n)) {
            found.push(cmdline);
        }
    }
    found
}
