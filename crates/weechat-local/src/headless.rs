//! A dedicated `weechat-headless` managed by the app.
//!
//! Layout: one WeeChat home directory (`--dir`), relay api on the UNIX socket
//! `<dir>/relay-api.sock` (permissions 0600, WeeChat's default), password stored with
//! `/secure`. The password is injected through WeeChat's FIFO during a one-off
//! provisioning run so it never appears on a command line.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::{Error, Result};

pub const DEFAULT_UNIT: &str = "blether-weechat";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Managed {
    /// WeeChat home (`--dir`).
    pub dir: PathBuf,
    /// systemd user unit name (without `.service`).
    pub unit: String,
}

/// Path of an executable in `PATH`.
pub fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?.to_str()?.split(':').map(|d| Path::new(d).join(name)).find(|p| p.is_file())
}

/// Version of the installed `weechat-headless`, if any.
pub async fn installed_version() -> Option<String> {
    let out = Command::new("weechat-headless").arg("--version").output().await.ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

async fn run(cmd: &mut Command) -> Result<String> {
    let out = cmd.stdin(Stdio::null()).output().await?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(Error::Failed(format!(
            "{:?} failed: {}",
            cmd.as_std().get_program(),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

impl Managed {
    pub fn new(dir: impl Into<PathBuf>, unit: impl Into<String>) -> Self {
        Self { dir: dir.into(), unit: unit.into() }
    }

    /// `$XDG_DATA_HOME/blether/weechat` with unit `blether-weechat` (or the unit named by
    /// `BLETHER_MANAGED_UNIT`, for tests run beside a real one).
    pub fn default_location() -> Self {
        Self::new(crate::data_home().join("blether").join("weechat"), unit_name())
    }

    pub fn socket_path(&self) -> PathBuf {
        self.dir.join("relay-api.sock")
    }

    pub fn is_provisioned(&self) -> bool {
        self.dir.join("relay.conf").is_file() && self.dir.join("sec.conf").is_file()
    }

    /// Create the WeeChat home, add the UNIX-socket api relay and store `password`.
    /// Runs WeeChat once and waits for it to save and quit. Safe to re-run (rotates
    /// the password). Must not be called while the service is running.
    pub async fn provision(&self, password: &str) -> Result<()> {
        if password.is_empty() || password.chars().any(char::is_control) || password.trim() != password {
            return Err(Error::Failed("password must be non-empty, without control characters or surrounding spaces".into()));
        }
        let exe = which("weechat-headless").ok_or(Error::NotInstalled("weechat-headless"))?;
        std::fs::create_dir_all(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let fifo = self.dir.join("provision_fifo");
        let _ = std::fs::remove_file(&fifo);
        let startup = [
            format!("/set fifo.file.path {}", fifo.display()),
            "/fifo enable".to_owned(),
            "/relay addreplace unix.api ${weechat_runtime_dir}/relay-api.sock".to_owned(),
        ]
        .join(";");
        let mut child = Command::new(exe)
            .arg("--dir")
            .arg(&self.dir)
            .arg("-r")
            .arg(startup)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;

        wait_for(|| fifo.exists(), Duration::from_secs(15), "WeeChat FIFO").await?;
        // `/secure set <name> <value>` takes the rest of the line verbatim.
        let commands = format!(
            "core.weechat */secure set relay {password}\n\
             core.weechat */set relay.network.password \"${{sec.data.relay}}\"\n\
             core.weechat */set relay.network.allow_empty_password off\n\
             core.weechat */save\n\
             core.weechat */quit\n"
        );
        let mut f = tokio::fs::OpenOptions::new().write(true).open(&fifo).await?;
        f.write_all(commands.as_bytes()).await?;
        f.flush().await?;
        drop(f);
        match tokio::time::timeout(Duration::from_secs(15), child.wait()).await {
            Ok(status) => {
                let status = status?;
                if !status.success() {
                    return Err(Error::Failed(format!("provisioning WeeChat exited with {status}")));
                }
            }
            Err(_) => {
                let _ = child.kill().await;
                return Err(Error::Timeout("WeeChat did not quit after provisioning".into()));
            }
        }
        let _ = std::fs::remove_file(&fifo);
        if !self.is_provisioned() {
            return Err(Error::Failed("WeeChat did not save its configuration".into()));
        }
        Ok(())
    }

    /// Contents of the systemd user unit. WeeChat keeps every file under `--dir`, the relay
    /// socket included, so with `namespaces` the service may write there and nowhere else
    /// (`ProtectSystem=strict` leaves `/home` writable: `ProtectHome=read-only` covers it).
    /// Those directives need a mount namespace, which a user service cannot set up where
    /// unprivileged user namespaces are restricted (Ubuntu 24.04's AppArmor default): without
    /// `namespaces` the unit keeps only the sandbox that needs none, rather than not starting
    /// ([`sandbox_namespaces`] tells which).
    pub fn unit_file(&self, exe: &Path, namespaces: bool) -> String {
        let mut sandbox = String::from("NoNewPrivileges=true\n");
        if namespaces {
            for d in NAMESPACED_SANDBOX {
                sandbox.push_str(d);
                sandbox.push('\n');
            }
            sandbox.push_str(&format!("ReadWritePaths={}\n", systemd_quote_rw_path(&self.dir)));
        }
        sandbox.push_str("RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6\nSystemCallFilter=@system-service\nUMask=0077\n");
        format!(
            "[Unit]\n\
             Description=WeeChat (headless) managed by Blether\n\
             Documentation=https://weechat.org/doc/\n\
             After=network-online.target\n\
             Wants=network-online.target\n\n\
             [Service]\n\
             Type=simple\n\
             ExecStart={} --dir {}\n\
             Restart=on-failure\n\
             RestartSec=5\n\
             {sandbox}\n\
             [Install]\n\
             WantedBy=default.target\n",
            exe.display(),
            systemd_escape_path(&self.dir),
        )
    }

    /// `~/.config/systemd/user/<unit>.service`, or in `BLETHER_SYSTEMD_UNIT_DIR` (tests: a
    /// directory systemd reads, such as `$XDG_RUNTIME_DIR/systemd/user`).
    pub fn unit_path(&self) -> PathBuf {
        let dir = std::env::var_os("BLETHER_SYSTEMD_UNIT_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| crate::config_home().join("systemd/user"));
        dir.join(format!("{}.service", self.unit))
    }

    /// Write the unit file (sandboxed as far as this system lets a user service be) and
    /// reload systemd.
    pub async fn install_unit(&self) -> Result<PathBuf> {
        let exe = which("weechat-headless").ok_or(Error::NotInstalled("weechat-headless"))?;
        let path = self.unit_path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(&path, self.unit_file(&exe, sandbox_namespaces().await))?;
        run(Command::new("systemctl").args(["--user", "daemon-reload"])).await?;
        Ok(path)
    }

    /// `systemctl --user enable --now` (start at login and now).
    pub async fn enable_now(&self) -> Result<()> {
        run(Command::new("systemctl").args(["--user", "enable", "--now", &self.service()])).await.map(drop)
    }

    pub async fn start(&self) -> Result<()> {
        run(Command::new("systemctl").args(["--user", "start", &self.service()])).await.map(drop)
    }

    pub async fn stop(&self) -> Result<()> {
        run(Command::new("systemctl").args(["--user", "stop", &self.service()])).await.map(drop)
    }

    /// `systemctl --user enable` or `disable`: start at login or not.
    pub async fn set_enabled(&self, enabled: bool) -> Result<()> {
        let verb = if enabled { "enable" } else { "disable" };
        run(Command::new("systemctl").args(["--user", verb, &self.service()])).await.map(drop)
    }

    /// Started at login.
    pub async fn is_enabled(&self) -> bool {
        Command::new("systemctl")
            .args(["--user", "is-enabled", "--quiet", &self.service()])
            .status()
            .await
            .is_ok_and(|s| s.success())
    }

    pub async fn restart(&self) -> Result<()> {
        run(Command::new("systemctl").args(["--user", "restart", &self.service()])).await.map(drop)
    }

    /// When the service last started (seconds since the epoch), while it runs. `None` also
    /// with systemd before 248, which cannot give it as such.
    pub async fn active_since(&self) -> Option<i64> {
        let out = run(Command::new("systemctl").args(["--user", "show", "--timestamp=unix", "-p", "ActiveEnterTimestamp,ActiveState", &self.service()])).await.ok()?;
        active_since_of(&out)
    }

    /// The service's last `lines` lines of the journal (what systemd and WeeChat printed).
    pub async fn journal(&self, lines: u32) -> Result<String> {
        run(Command::new("journalctl")
            .args(["--user", "--no-pager", "--output", "short-iso", "-n"])
            .arg(lines.to_string())
            .args(["-u", &self.service()]))
        .await
    }

    pub async fn is_active(&self) -> bool {
        Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", &self.service()])
            .status()
            .await
            .is_ok_and(|s| s.success())
    }

    /// Run as a transient unit (`systemd-run --user`), without installing anything.
    pub async fn start_transient(&self) -> Result<()> {
        let exe = which("weechat-headless").ok_or(Error::NotInstalled("weechat-headless"))?;
        run(Command::new("systemd-run")
            .args(["--user", "--collect", "--quiet", "--unit", &self.unit, "--"])
            .arg(exe)
            .arg("--dir")
            .arg(&self.dir))
        .await
        .map(drop)
    }

    /// Wait until the relay socket accepts connections.
    pub async fn wait_ready(&self, timeout: Duration) -> Result<()> {
        let sock = self.socket_path();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if tokio::net::UnixStream::connect(&sock).await.is_ok() {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(Error::Timeout(format!("relay socket {}", sock.display())));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    fn service(&self) -> String {
        format!("{}.service", self.unit)
    }
}

/// The unit's name: `blether-weechat`, or `BLETHER_MANAGED_UNIT` (letters, digits, `-`).
pub fn unit_name() -> String {
    std::env::var("BLETHER_MANAGED_UNIT")
        .ok()
        .filter(|u| !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or_else(|| DEFAULT_UNIT.to_owned())
}

/// The sandbox directives that need a mount namespace (besides `ReadWritePaths=`).
const NAMESPACED_SANDBOX: [&str; 6] = [
    "ProtectSystem=strict",
    "ProtectHome=read-only",
    "PrivateTmp=true",
    "PrivateDevices=true",
    "ProtectKernelTunables=true",
    "ProtectControlGroups=true",
];

/// Whether a user service may set up the mount namespace of [`NAMESPACED_SANDBOX`]: a
/// transient service with those directives is run once.
pub async fn sandbox_namespaces() -> bool {
    let mut cmd = Command::new("systemd-run");
    cmd.args(["--user", "--wait", "--collect", "--quiet"]);
    for d in NAMESPACED_SANDBOX {
        cmd.args(["-p", d]);
    }
    cmd.arg("true").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let ok = cmd.status().await.is_ok_and(|s| s.success());
    if !ok {
        eprintln!("blether: this system does not let a user service use mount namespaces; the managed WeeChat runs with a smaller sandbox");
    }
    ok
}

/// Quote a path for an `ExecStart=` line.
fn systemd_escape_path(p: &Path) -> String {
    let s = p.display().to_string();
    if s.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\' || c == '%' || c == '$') {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$"))
    } else {
        s
    }
}

/// Quote a path for a `ReadWritePaths=` line: specifiers (`%`) are expanded there, but not
/// variables (`$`), unlike on `ExecStart=`.
fn systemd_quote_rw_path(p: &Path) -> String {
    let s = p.display().to_string();
    if s.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\' || c == '%') {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
    } else {
        s
    }
}

pub(crate) async fn wait_for(mut cond: impl FnMut() -> bool, timeout: Duration, what: &str) -> Result<()> {
    let deadline = tokio::time::Instant::now() + timeout;
    while !cond() {
        if tokio::time::Instant::now() >= deadline {
            return Err(Error::Timeout(what.to_owned()));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

/// The start time in `systemctl show --timestamp=unix` (`ActiveEnterTimestamp=@<seconds>`),
/// while the service is active. On the wall clock, as now is: no clocks to match (a monotonic
/// one stops while suspended, the boot one does not).
fn active_since_of(show: &str) -> Option<i64> {
    let field = |k: &str| show.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='));
    if field("ActiveState") != Some("active") {
        return None;
    }
    field("ActiveEnterTimestamp")?.strip_prefix('@')?.trim().parse().ok().filter(|t| *t > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_time_is_read_on_the_wall_clock() {
        assert_eq!(active_since_of("ActiveState=active\nActiveEnterTimestamp=@1797772180\n"), Some(1_797_772_180));
        assert_eq!(active_since_of("ActiveEnterTimestamp=@1797772180\nActiveState=inactive\n"), None);
        assert_eq!(active_since_of("ActiveState=active\nActiveEnterTimestamp=\n"), None, "never started");
        assert_eq!(active_since_of("ActiveState=active\nActiveEnterTimestamp=Sat 2026-12-20 10:00:00 UTC\n"), None);
    }

    #[test]
    fn unit_file_quotes_paths() {
        let m = Managed::new("/home/a b/.local/share/blether/weechat", "x");
        let unit = m.unit_file(Path::new("/usr/bin/weechat-headless"), true);
        assert!(unit.contains("ExecStart=/usr/bin/weechat-headless --dir \"/home/a b/.local/share/blether/weechat\""));
        assert!(unit.contains("ReadWritePaths=\"/home/a b/.local/share/blether/weechat\"\n"));
        let m = Managed::new("/h/u/w", "x");
        let unit = m.unit_file(Path::new("/usr/bin/wh"), true);
        assert!(unit.contains("ExecStart=/usr/bin/wh --dir /h/u/w\n"));
        assert!(unit.contains("ReadWritePaths=/h/u/w\n"));
        // `$` is doubled where variables are expanded (ExecStart), `%` everywhere.
        let m = Managed::new("/h/$u/50%", "x");
        let unit = m.unit_file(Path::new("/usr/bin/wh"), true);
        assert!(unit.contains("ExecStart=/usr/bin/wh --dir \"/h/$$u/50%%\"\n"), "{unit}");
        assert!(unit.contains("ReadWritePaths=\"/h/$u/50%%\"\n"), "{unit}");
    }

    fn service_section(unit: &str) -> &str {
        unit.split("[Service]\n").nth(1).unwrap().split("\n[").next().unwrap()
    }

    #[test]
    fn unit_file_is_hardened() {
        let unit = Managed::new("/h/u/w", "x").unit_file(Path::new("/usr/bin/wh"), true);
        let service = service_section(&unit);
        for line in [
            "NoNewPrivileges=true",
            "ProtectSystem=strict",
            "ProtectHome=read-only",
            "ReadWritePaths=/h/u/w",
            "PrivateTmp=true",
            "PrivateDevices=true",
            "ProtectKernelTunables=true",
            "ProtectControlGroups=true",
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
            "SystemCallFilter=@system-service",
            "UMask=0077",
        ] {
            assert_eq!(service.lines().filter(|l| *l == line).count(), 1, "{line} in\n{service}");
        }
    }

    #[test]
    fn without_namespaces_the_unit_keeps_the_rest_of_the_sandbox() {
        let unit = Managed::new("/h/u/w", "x").unit_file(Path::new("/usr/bin/wh"), false);
        let service = service_section(&unit);
        for line in ["NoNewPrivileges=true", "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6", "SystemCallFilter=@system-service", "UMask=0077"] {
            assert_eq!(service.lines().filter(|l| *l == line).count(), 1, "{line} in\n{service}");
        }
        for word in ["Protect", "Private", "ReadWritePaths"] {
            assert!(!service.contains(word), "{word} in\n{service}");
        }
        assert!(unit.ends_with("[Install]\nWantedBy=default.target\n"), "{unit}");
    }
}
