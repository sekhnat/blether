//! SSH tunnels to a remote relay, using the system OpenSSH client.
//!
//! `ssh -N -L <local.sock>:<remote>` forwards a local UNIX socket to either a remote
//! UNIX socket (e.g. `/run/user/1000/weechat/relay_socket`) or a remote `host:port`.
//! Without [`TunnelConfig::askpass`], `BatchMode=yes` is used: keys must come from an
//! agent or unencrypted key files (as configured in `~/.ssh/config`). With it, ssh's
//! password and passphrase prompts are passed to the app (see [`askpass`]).

pub mod askpass;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteTarget {
    /// Remote UNIX socket path (relay added with `/relay add unix.api <path>`).
    Unix(String),
    /// Remote TCP address as seen from the SSH server, usually `localhost:9000`.
    Tcp { host: String, port: u16 },
}

impl RemoteTarget {
    fn forward_spec(&self) -> String {
        match self {
            RemoteTarget::Unix(p) => p.clone(),
            RemoteTarget::Tcp { host, port } => format!("{host}:{port}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TunnelConfig {
    /// SSH destination: a `Host` alias from `~/.ssh/config` or `user@host`.
    pub destination: String,
    pub port: Option<u16>,
    pub remote: RemoteTarget,
    /// Local socket to create.
    pub local_socket: PathBuf,
    /// Extra `-o` options.
    pub options: Vec<String>,
    /// Answer password and passphrase prompts through the app; `None` keeps `BatchMode=yes`.
    pub askpass: Option<askpass::Askpass>,
}

/// A running tunnel; the `ssh` process is killed when dropped.
pub struct Tunnel {
    child: Child,
    pub local_socket: PathBuf,
}

impl Tunnel {
    pub async fn open(cfg: &TunnelConfig) -> Result<Tunnel> {
        let ssh = crate::headless::which("ssh").ok_or(Error::NotInstalled("ssh"))?;
        if let Some(parent) = cfg.local_socket.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_file(&cfg.local_socket);
        let mut cmd = Command::new(ssh);
        cmd.arg("-N");
        match &cfg.askpass {
            Some(a) => {
                cmd.args(["-o", "BatchMode=no"])
                    .env("SSH_ASKPASS", &a.program)
                    .env("SSH_ASKPASS_REQUIRE", "force")
                    .env(askpass::SOCKET_ENV, &a.socket);
            }
            None => {
                cmd.args(["-o", "BatchMode=yes"]);
            }
        }
        cmd.args(["-o", "ExitOnForwardFailure=yes"])
            .args(["-o", "ServerAliveInterval=30"])
            .args(["-o", "ServerAliveCountMax=3"])
            .args(["-o", "StreamLocalBindUnlink=yes"])
            .args(["-o", "StreamLocalBindMask=0177"]);
        for o in &cfg.options {
            cmd.args(["-o", o]);
        }
        if let Some(p) = cfg.port {
            cmd.args(["-p", &p.to_string()]);
        }
        cmd.arg("-L")
            .arg(format!("{}:{}", cfg.local_socket.display(), cfg.remote.forward_spec()))
            .arg("--")
            .arg(&cfg.destination)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn()?;

        const TIMEOUT: Duration = Duration::from_secs(30);
        let mut deadline = tokio::time::Instant::now() + TIMEOUT;
        loop {
            // Time spent typing a password does not count.
            if cfg.askpass.as_ref().is_some_and(|a| a.pending.load(Ordering::SeqCst) > 0) {
                deadline = tokio::time::Instant::now() + TIMEOUT;
            }
            if cfg.local_socket.exists() {
                return Ok(Tunnel { child, local_socket: cfg.local_socket.clone() });
            }
            if let Some(status) = child.try_wait()? {
                let mut err = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut err).await;
                }
                return Err(Error::Failed(format!("ssh exited ({status}): {}", err.trim())));
            }
            if tokio::time::Instant::now() >= deadline {
                let _ = child.kill().await;
                return Err(Error::Timeout(format!("ssh tunnel to {}", cfg.destination)));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Whether the ssh process is still running.
    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Wait for the ssh process to exit; returns its stderr.
    pub async fn wait_exit(&mut self) -> String {
        let _ = self.child.wait().await;
        let mut err = String::new();
        if let Some(mut stderr) = self.child.stderr.take() {
            let _ = stderr.read_to_string(&mut err).await;
        }
        err.trim().to_owned()
    }

    pub async fn close(mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill().await;
            let _ = std::fs::remove_file(&self.local_socket);
        }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        // Only clean up the socket if our ssh still owned it: after it exited, the path
        // may already belong to a replacement tunnel.
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.start_kill();
            let _ = std::fs::remove_file(&self.local_socket);
        }
    }
}

/// Local socket path for a tunnel identified by `id`.
pub fn local_socket_for(id: &str) -> PathBuf {
    crate::runtime_dir().join("blether").join(format!("tunnel-{}.sock", safe_name(id)))
}

/// Socket where the tunnel identified by `id` asks for passwords ([`askpass::AskpassServer`]).
pub fn askpass_socket_for(id: &str) -> PathBuf {
    crate::runtime_dir().join("blether").join(format!("askpass-{}.sock", safe_name(id)))
}

fn safe_name(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// Can we log in to `destination` non-interactively?
pub async fn can_connect(destination: &str) -> bool {
    Command::new("ssh")
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "--", destination, "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}
