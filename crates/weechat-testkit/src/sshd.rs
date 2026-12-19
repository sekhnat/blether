//! A private, unprivileged `sshd` on loopback for real SSH tunnel tests: temporary host and
//! client keys, public-key auth only, for the current user. Killed on drop.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct TestSshd {
    _dir: tempfile::TempDir,
    dir: PathBuf,
    child: Child,
    pub port: u16,
}

fn keygen(path: &Path, passphrase: &str) -> bool {
    Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", passphrase, "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

impl TestSshd {
    /// Start sshd; `None` if OpenSSH (server and client) is not installed.
    pub fn start() -> Option<TestSshd> {
        Self::start_with_passphrase("")
    }

    /// Like [`TestSshd::start`], with the client key encrypted by `passphrase` (empty: none),
    /// so ssh has to ask for it.
    pub fn start_with_passphrase(passphrase: &str) -> Option<TestSshd> {
        crate::required("OpenSSH (sshd, ssh and ssh-keygen)", Self::try_start(passphrase))
    }

    fn try_start(passphrase: &str) -> Option<TestSshd> {
        let sshd = ["/usr/bin/sshd", "/usr/sbin/sshd"].into_iter().find(|p| Path::new(p).exists())?;
        crate::which("ssh")?;
        let tmp = tempfile::Builder::new().prefix("blether-sshd-").tempdir().ok()?;
        let dir = tmp.path().to_path_buf();
        if !keygen(&dir.join("host_key"), "") || !keygen(&dir.join("client_key"), passphrase) {
            return None;
        }
        std::fs::copy(dir.join("client_key.pub"), dir.join("authorized_keys")).ok()?;
        let host_pub = std::fs::read_to_string(dir.join("host_key.pub")).ok()?;
        let port = crate::free_port();
        std::fs::write(dir.join("known_hosts"), format!("[127.0.0.1]:{port} {host_pub}")).ok()?;
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host_key\nAuthorizedKeysFile {d}/authorized_keys\n\
             PidFile {d}/sshd.pid\nUsePAM no\nStrictModes no\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\nPubkeyAuthentication yes\nAllowStreamLocalForwarding yes\n\
             AllowTcpForwarding yes\n",
            d = dir.display()
        );
        std::fs::write(dir.join("sshd_config"), config).ok()?;
        let log = std::fs::File::create(dir.join("sshd.log")).ok()?;
        let child = Command::new(sshd)
            .args(["-D", "-e", "-f"])
            .arg(dir.join("sshd_config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .ok()?;
        let mut me = TestSshd { _dir: tmp, dir, child, port };
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            if Instant::now() > deadline || me.child.try_wait().ok().flatten().is_some() {
                eprintln!("sshd did not start:\n{}", me.log());
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(me)
    }

    pub fn destination(&self) -> String {
        "127.0.0.1".into()
    }

    /// `ssh -o` options that authenticate with the test key and pin the test host key,
    /// without reading or writing the user's `~/.ssh`.
    pub fn client_options(&self) -> Vec<String> {
        vec![
            format!("IdentityFile={}", self.dir.join("client_key").display()),
            "IdentitiesOnly=yes".into(),
            "IdentityAgent=none".into(),
            format!("UserKnownHostsFile={}", self.dir.join("known_hosts").display()),
            "StrictHostKeyChecking=yes".into(),
        ]
    }

    /// The client's private key (OpenSSH text), for clients that do not read ssh options.
    pub fn client_key(&self) -> String {
        std::fs::read_to_string(self.dir.join("client_key")).unwrap_or_default()
    }

    /// The host key's fingerprint, as `ssh-keygen -l` shows it (`SHA256:…`).
    pub fn host_key_fingerprint(&self) -> String {
        let out = Command::new("ssh-keygen").args(["-l", "-E", "sha256", "-f"]).arg(self.dir.join("host_key.pub")).output().unwrap();
        String::from_utf8_lossy(&out.stdout).split_whitespace().nth(1).unwrap_or_default().to_owned()
    }

    /// Let another public key (an `authorized_keys` line) sign in too.
    pub fn authorize(&self, public_key: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(self.dir.join("authorized_keys")).unwrap();
        writeln!(f, "{}", public_key.trim()).unwrap();
    }

    /// Kill every live SSH session but keep the server listening (like a network drop).
    pub fn drop_connections(&self) -> usize {
        let pids: Vec<String> = descendants(self.child.id()).iter().map(u32::to_string).collect();
        if !pids.is_empty() {
            let _ = Command::new("kill").arg("-TERM").args(&pids).stderr(Stdio::null()).status();
        }
        pids.len()
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("sshd.log")).unwrap_or_default()
    }

    /// The sign-ins sshd has logged, once there are `expected` (or after 5 s). sshd's monitor
    /// logs one after answering the session, so the client can be connected before it is.
    pub fn accepted(&self, expected: usize) -> usize {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let n = self.log().matches("Accepted publickey").count();
            if n >= expected || std::time::Instant::now() >= deadline {
                return n;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// All descendants of `pid` (sshd-session processes call setsid, so process groups miss them).
fn descendants(pid: u32) -> Vec<u32> {
    let mut parents = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(child) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else { continue };
        // pid (comm) state ppid ... — comm may contain spaces, so split after the last ')'.
        let ppid = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse::<u32>().ok());
        if let Some(ppid) = ppid {
            parents.push((child, ppid));
        }
    }
    let mut out = vec![];
    let mut frontier = vec![pid];
    while let Some(p) = frontier.pop() {
        for &(c, pp) in &parents {
            if pp == p {
                out.push(c);
                frontier.push(c);
            }
        }
    }
    out
}

impl Drop for TestSshd {
    fn drop(&mut self) {
        // Simulate the server going away: end the listener and every live session.
        let pids: Vec<String> = descendants(self.child.id()).iter().map(u32::to_string).collect();
        if !pids.is_empty() {
            let _ = Command::new("kill").arg("-TERM").args(&pids).stderr(Stdio::null()).status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
