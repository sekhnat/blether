//! Answering `ssh`'s password and passphrase prompts from the app.
//!
//! With `SSH_ASKPASS_REQUIRE=force`, OpenSSH (8.4+) runs `$SSH_ASKPASS <prompt>` for every
//! question instead of reading a terminal. We point it at the app's own binary: started
//! with `BLETHER_ASKPASS_SOCK` set, it runs [`helper_main`], which hands the prompt to the
//! running app over a private UNIX socket ([`AskpassServer`]) and prints the answer.
//!
//! Wire format, one request per connection. Request: `SSH_ASKPASS_PROMPT` value, `\n`,
//! prompt text, then EOF. Reply: `1` followed by the answer, or `0` for "no answer"
//! (the helper exits 1, which ssh treats as cancelled).

use std::future::Future;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

/// Environment variable naming the app's askpass socket; its presence makes the binary act
/// as the helper.
pub const SOCKET_ENV: &str = "BLETHER_ASKPASS_SOCK";

/// The most bytes of a request read: ssh's prompts are a few lines (a host key question,
/// the longest, is under 1 KiB).
const MAX_REQUEST: usize = 64 << 10;

/// What ssh is asking for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    /// `Enter passphrase for key '<path>':`
    Passphrase { key: String },
    /// `user@host's password:`
    Password,
    /// Unknown host key, `… (yes/no/[fingerprint])?`. Always refused.
    HostKey,
    /// A notice that wants no answer (`SSH_ASKPASS_PROMPT=none`, e.g. "touch your key").
    Notice,
    /// A yes/no confirmation (`SSH_ASKPASS_PROMPT=confirm`). Always refused.
    Confirm,
    /// Anything else, e.g. a keyboard-interactive one-time code.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The prompt as ssh wrote it, trimmed.
    pub text: String,
    pub kind: PromptKind,
}

/// Classify a prompt from its text and `SSH_ASKPASS_PROMPT` value.
pub fn classify(text: &str, mode: &str) -> Prompt {
    let text = text.trim().to_owned();
    let kind = if mode == "none" {
        PromptKind::Notice
    } else if text.contains("(yes/no") {
        PromptKind::HostKey
    } else if mode == "confirm" {
        PromptKind::Confirm
    } else if let Some(rest) = text.strip_prefix("Enter passphrase for key '") {
        let key = rest.rsplit_once('\'').map_or(rest, |(k, _)| k).to_owned();
        PromptKind::Passphrase { key }
    } else if text.starts_with("Enter passphrase") {
        PromptKind::Passphrase { key: String::new() }
    } else if text.ends_with("'s password:") || text == "Password:" {
        PromptKind::Password
    } else {
        PromptKind::Other
    };
    Prompt { text, kind }
}

/// The app's answer to one prompt; `None` cancels it.
pub type Handler = Arc<dyn Fn(Prompt) -> Pin<Box<dyn Future<Output = Option<String>> + Send>> + Send + Sync>;

/// How a tunnel's `ssh` reaches the app (see [`super::TunnelConfig::askpass`]).
#[derive(Clone, Debug)]
pub struct Askpass {
    /// Program to run as `SSH_ASKPASS`: the app's own binary.
    pub program: PathBuf,
    pub socket: PathBuf,
    /// Prompts waiting for an answer; the tunnel's start-up timeout is paused meanwhile.
    pub pending: Arc<AtomicUsize>,
}

/// Listens on a private socket and answers the helper's requests. Stops when dropped.
pub struct AskpassServer {
    socket: PathBuf,
    pending: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl AskpassServer {
    /// Bind `socket` (mode 0600). Host-key questions and confirmations are refused and
    /// notices acknowledged without calling `handler`.
    pub fn bind(socket: &Path, handler: Handler) -> std::io::Result<AskpassServer> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = socket.parent() {
            std::fs::create_dir_all(parent)?;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        let _ = std::fs::remove_file(socket);
        let listener = UnixListener::bind(socket)?;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
        let pending = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn(serve(listener, handler, pending.clone()));
        Ok(AskpassServer { socket: socket.to_owned(), pending, task })
    }

    /// The tunnel configuration that makes `ssh` ask this server, through `program`.
    pub fn askpass(&self, program: PathBuf) -> Askpass {
        Askpass { program, socket: self.socket.clone(), pending: self.pending.clone() }
    }
}

impl Drop for AskpassServer {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_file(&self.socket);
    }
}

async fn serve(listener: UnixListener, handler: Handler, pending: Arc<AtomicUsize>) {
    loop {
        let Ok((mut stream, _)) = listener.accept().await else { continue };
        // Only our own user may ask (the socket is 0600 in a 0700 directory as well).
        let me = my_uid();
        if stream.peer_cred().map(|c| c.uid()).ok() != Some(me) {
            continue;
        }
        let handler = handler.clone();
        let pending = pending.clone();
        tokio::spawn(async move {
            let mut req = Vec::new();
            if (&mut stream).take(MAX_REQUEST as u64).read_to_end(&mut req).await.is_err() {
                return;
            }
            let req = String::from_utf8_lossy(&req);
            let (mode, text) = req.split_once('\n').unwrap_or(("", &req));
            let prompt = classify(text, mode);
            let answer = match prompt.kind {
                PromptKind::Notice => Some(String::new()),
                PromptKind::HostKey | PromptKind::Confirm => None,
                _ => {
                    pending.fetch_add(1, Ordering::SeqCst);
                    let _guard = Decrement(&pending);
                    handler(prompt).await
                }
            };
            let reply = match answer {
                Some(a) => [b"1".as_slice(), a.as_bytes()].concat(),
                None => b"0".to_vec(),
            };
            let _ = stream.write_all(&reply).await;
            let _ = stream.shutdown().await;
        });
    }
}

struct Decrement<'a>(&'a AtomicUsize);

impl Drop for Decrement<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn my_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    // The owner of /proc/self is our real uid; avoids a libc dependency.
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(u32::MAX)
}

/// Client side: ask the app at `socket`. `Ok(None)` means cancelled.
pub fn ask(socket: &Path, text: &str, mode: &str) -> std::io::Result<Option<String>> {
    let mut s = std::os::unix::net::UnixStream::connect(socket)?;
    s.write_all(format!("{mode}\n{text}").as_bytes())?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut reply = Vec::new();
    s.read_to_end(&mut reply)?;
    Ok(match reply.split_first() {
        Some((b'1', rest)) => Some(String::from_utf8_lossy(rest).into_owned()),
        _ => None,
    })
}

/// Whether this process was started by ssh as the askpass helper.
pub fn is_helper() -> bool {
    std::env::var_os(SOCKET_ENV).is_some()
}

/// Run as `SSH_ASKPASS`: ask the app, print the answer, exit 0 (or 1 when cancelled).
pub fn helper_main() -> ! {
    let socket = PathBuf::from(std::env::var_os(SOCKET_ENV).unwrap_or_default());
    let text = std::env::args().nth(1).unwrap_or_default();
    let mode = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    match ask(&socket, &text, &mode) {
        Ok(Some(answer)) => {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{answer}");
            let _ = out.flush();
            std::process::exit(0)
        }
        _ => std::process::exit(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_openssh_prompts() {
        // Strings recorded from OpenSSH 10.
        assert_eq!(
            classify("Enter passphrase for key '/home/me/.ssh/id_ed25519': ", "").kind,
            PromptKind::Passphrase { key: "/home/me/.ssh/id_ed25519".into() }
        );
        assert_eq!(classify("me@example.org's password: ", "").kind, PromptKind::Password);
        assert_eq!(classify("Password:", "").kind, PromptKind::Password);
        let host = "The authenticity of host '[127.0.0.1]:22999 ([127.0.0.1]:22999)' can't be established.\n\
                    ED25519 key fingerprint is: SHA256:mCfl\nThis key is not known by any other names.\n\
                    Are you sure you want to continue connecting (yes/no/[fingerprint])? ";
        assert_eq!(classify(host, "").kind, PromptKind::HostKey);
        assert_eq!(classify("Confirm user presence for key ED25519-SK", "none").kind, PromptKind::Notice);
        assert_eq!(classify("Allow shared connection to host?", "confirm").kind, PromptKind::Confirm);
        assert_eq!(classify("Verification code: ", "").kind, PromptKind::Other);
        assert_eq!(classify("Verification code: ", "").text, "Verification code:");
    }

    fn handler(answer: Option<&'static str>, seen: Arc<std::sync::Mutex<Vec<Prompt>>>) -> Handler {
        Arc::new(move |p| {
            seen.lock().unwrap().push(p);
            Box::pin(async move { answer.map(str::to_owned) })
        })
    }

    async fn ask_async(socket: PathBuf, text: &'static str, mode: &'static str) -> Option<String> {
        tokio::task::spawn_blocking(move || ask(&socket, text, mode).unwrap()).await.unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn round_trip_answer_cancel_and_refusals() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("sub").join("a.sock");
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let server = AskpassServer::bind(&sock, handler(Some("s3cret pass"), seen.clone())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&sock).unwrap().permissions().mode() & 0o777, 0o600);

        let a = ask_async(sock.clone(), "Enter passphrase for key '/k': ", "").await;
        assert_eq!(a.as_deref(), Some("s3cret pass"));
        assert_eq!(seen.lock().unwrap()[0].kind, PromptKind::Passphrase { key: "/k".into() });

        // Host keys are refused and notices acknowledged without asking the handler.
        assert_eq!(ask_async(sock.clone(), "continue connecting (yes/no/[fingerprint])? ", "").await, None);
        assert_eq!(ask_async(sock.clone(), "Touch your key", "none").await.as_deref(), Some(""));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(server.pending.load(Ordering::SeqCst), 0);
        // A request is read up to MAX_REQUEST bytes, however much is sent.
        let long: &'static str = Box::leak(format!("Verification code {}: ", "x".repeat(MAX_REQUEST * 2)).into_boxed_str());
        let _ = tokio::task::spawn_blocking({
            let sock = sock.clone();
            move || ask(&sock, long, "")
        })
        .await
        .unwrap();
        let last = seen.lock().unwrap().last().cloned().unwrap();
        assert!(last.text.len() < MAX_REQUEST, "{}", last.text.len());
        drop(server);
        assert!(!sock.exists());

        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let _server = AskpassServer::bind(&sock, handler(None, seen.clone())).unwrap();
        assert_eq!(ask_async(sock.clone(), "me@h's password: ", "").await, None);
        assert_eq!(seen.lock().unwrap()[0].kind, PromptKind::Password);
    }
}
