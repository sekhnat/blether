//! Connecting: resolving a profile to an endpoint, SSH tunnels and their prompts, and the
//! connection's life (network changes, off screen, retry, disconnect).

use super::*;

impl Core {
    /// The device moved to another network, or has one again (Android's network callback):
    /// connections over the old one are dead even if nothing noticed yet, so reopen Blether's
    /// SSH tunnel and reconnect now.
    pub async fn network_changed(&self) {
        self.network.send_modify(|n| *n += 1);
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.reconnect_now();
        }
    }

    /// Blether went off screen or came back (Android): off screen the relay is pinged every
    /// [`PING_OFF_SCREEN`] instead of every [`PING_ON_SCREEN`], to wake the phone's radio less.
    pub async fn set_off_screen(self: &Arc<Self>, off: bool) {
        self.mark_off_screen(off);
        // A phone takes back the memory of an app in the background first: the lines kept
        // for search (up to 32 MB) are fetched again by the next search instead.
        if off && cfg!(mobile) {
            self.state().search_cache.clear();
        }
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.set_ping_interval(self.ping_interval());
        }
        if !off {
            self.secure_on_screen();
        }
    }

    /// Only the flag of [`Core::set_off_screen`], for a core that is not connected yet (one
    /// started with no window). Going off screen keeps the newest line seen ([`Core::notify_missed`]).
    pub fn mark_off_screen(&self, off: bool) {
        self.off_screen.store(off, Ordering::Relaxed);
        if off {
            self.save_alerted();
        }
    }

    pub(super) fn ping_interval(&self) -> Duration {
        if self.off_screen.load(Ordering::Relaxed) { PING_OFF_SCREEN } else { PING_ON_SCREEN }
    }

    /// Check the connection now (a ping with a short timeout): one that died while Blether
    /// was off screen is replaced at once rather than at the next keepalive.
    pub async fn check_now(&self) {
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.ping_now();
        }
    }

    /// Use `program` as ssh's askpass helper (it must call
    /// `weechat_local::ssh::askpass::helper_main` when asked to); `None` disables prompts.
    pub fn set_askpass_program(&self, program: Option<PathBuf>) {
        *self.askpass_program.lock() = program;
    }

    /// Show a prompt; the receiver gets the answer (`None`: cancelled by the user) or an
    /// error when the prompt is withdrawn.
    pub(crate) fn ask_ssh(&self, make: impl FnOnce(u64) -> SshPrompt) -> (u64, oneshot::Receiver<Option<SshAnswer>>) {
        let id = self.next_prompt.fetch_add(1, Ordering::Relaxed);
        let prompt = make(id);
        let (tx, rx) = oneshot::channel();
        self.ssh_prompts.lock().insert(id, (prompt.clone(), tx));
        self.shell.emit(UiEvent::SshPrompt { prompt });
        (id, rx)
    }

    /// Prompts waiting for an answer, oldest first (for a UI that attaches late).
    pub fn ssh_prompts(&self) -> Vec<SshPrompt> {
        let mut v: Vec<SshPrompt> = self.ssh_prompts.lock().values().map(|(p, _)| p.clone()).collect();
        v.sort_by_key(|p| p.id);
        v
    }

    /// The user's answer to a prompt; `None` cancels it (and the SSH connection attempt).
    pub fn answer_ssh_prompt(&self, id: u64, answer: Option<SshAnswer>) {
        let entry = self.ssh_prompts.lock().remove(&id);
        if let Some((_, tx)) = entry {
            let _ = tx.send(answer);
            self.shell.emit(UiEvent::SshPromptDone { id });
        }
    }

    /// Close prompts without an answer (ssh is no longer waiting for them).
    pub(crate) fn withdraw_ssh_prompts(&self, ids: &[u64]) {
        for id in ids {
            if self.ssh_prompts.lock().remove(id).is_some() {
                self.shell.emit(UiEvent::SshPromptDone { id: *id });
            }
        }
    }

    pub(super) fn cancel_ssh_prompts(&self) {
        let ids: Vec<u64> = self.ssh_prompts.lock().keys().copied().collect();
        for id in ids {
            self.answer_ssh_prompt(id, None);
        }
    }

    pub(crate) fn ssh_secret_saved(&self, profile_id: &str, saved: bool) {
        self.shell.ssh_secret_saved(profile_id, saved);
    }

    pub(super) async fn resolve(profile: &Profile) -> Result<Resolved, String> {
        // Android has no local WeeChat to manage and no relay socket of its own: such profiles
        // come only from a settings file exported on a desktop.
        #[cfg(target_os = "android")]
        if let Some(what) = match &profile.target {
            Target::Remote { .. } | Target::Ssh { .. } => None,
            Target::Unix { .. } => Some("Local socket connections"),
            Target::Managed { .. } => Some("Built-in WeeChat connections"),
        } {
            return Err(format!("{what} are not available on Android."));
        }
        Ok(match &profile.target {
            Target::Remote { url, pinned_cert, proxy } => {
                let proxy = proxy.as_deref().filter(|p| !p.trim().is_empty()).map(Proxy::parse).transpose()?;
                let mut ep = Endpoint::parse(url).map_err(|e| e.to_string())?.with_proxy(proxy);
                if let Endpoint::Tcp { tls: Some(tls), .. } = &mut ep {
                    *tls = TlsConfig { pinned_sha256: pinned_cert.clone() };
                }
                Resolved { endpoint: ep, tunnel: None }
            }
            Target::Unix { path } => Resolved { endpoint: Endpoint::Unix { path: path.into() }, tunnel: None },
            Target::Managed { dir } => {
                let m = match dir {
                    Some(d) => Managed::new(d, weechat_local::headless::unit_name()),
                    None => Managed::default_location(),
                };
                if !m.is_active().await {
                    m.start().await.map_err(|e| format!("cannot start local WeeChat: {e}"))?;
                }
                m.wait_ready(Duration::from_secs(20)).await.map_err(|e| e.to_string())?;
                Resolved { endpoint: Endpoint::Unix { path: m.socket_path() }, tunnel: None }
            }
            Target::Ssh { destination, port, remote_socket, remote_port, options, host_key, .. } => {
                let remote = match (remote_socket.as_deref().filter(|s| !s.is_empty()), remote_port) {
                    (Some(path), _) => RemoteTarget::Unix(path.to_owned()),
                    (None, Some(p)) => RemoteTarget::Tcp { host: "localhost".into(), port: *p },
                    (None, None) => return Err("SSH profile needs a remote socket path or port".into()),
                };
                let local_socket = ssh::local_socket_for(&profile.id);
                #[cfg(mobile)]
                {
                    let _ = options;
                    let (user, host) = destination
                        .split_once('@')
                        .filter(|(u, h)| !u.is_empty() && !h.is_empty())
                        .ok_or("On Android, the SSH server is written as user@host.")?;
                    let id = profile.id.clone();
                    let key = tokio::task::spawn_blocking(move || crate::secrets::get(&id, crate::secrets::Kind::SshKey)).await.ok().flatten();
                    let cfg = blether_ssh::Config {
                        host: host.to_owned(),
                        port: port.unwrap_or(22),
                        user: user.to_owned(),
                        host_key: host_key.clone(),
                        key,
                        remote,
                        local_socket: local_socket.clone(),
                        prompts: None,
                    };
                    return Ok(Resolved { endpoint: Endpoint::Unix { path: local_socket }, tunnel: Some(TunnelPlan::Rust(cfg)) });
                }
                #[cfg(desktop)]
                let _ = host_key;
                let cfg = TunnelConfig {
                    destination: destination.clone(),
                    port: *port,
                    remote,
                    local_socket: local_socket.clone(),
                    options: options.clone(),
                    askpass: None,
                };
                Resolved { endpoint: Endpoint::Unix { path: local_socket }, tunnel: Some(TunnelPlan::Ssh(cfg)) }
            }
        })
    }

    /// Connect to a profile (replacing any current connection).
    ///
    /// The endpoint is resolved and the tunnel opened (which can wait for an SSH password)
    /// without the connection's lock: [`Core::retry_now`], [`Core::network_changed`] and the
    /// others do not wait for the sign-in. A disconnect, or another connect, meanwhile abandons
    /// this attempt.
    pub async fn connect(self: &Arc<Self>, profile: &Profile, credentials: Credentials) -> Result<(), String> {
        self.connect_with(profile, credentials, None).await
    }

    /// [`Core::connect`]. `typed`: the password was typed for this connection, and is kept
    /// (in the keyring when `Some(true)`) only once WeeChat accepts it, so a mistyped one never
    /// replaces a password that works.
    pub async fn connect_with(self: &Arc<Self>, profile: &Profile, credentials: Credentials, typed: Option<bool>) -> Result<(), String> {
        self.disconnect().await;
        if self.closed.load(Ordering::SeqCst) {
            return Err(CONNECT_ABANDONED.to_owned());
        }
        *self.typed_password.lock() =
            typed.map(|remember| super::TypedPassword { profile_id: profile.id.clone(), password: credentials.password.clone(), remember });
        self.reset_secure(Some(profile));
        let attempt = self.next_attempt();
        let current = || self.attempt.load(Ordering::SeqCst) == attempt;
        let abandoned = || Err(CONNECT_ABANDONED.to_owned());
        // A failure is told only by the attempt still wanted.
        let failed = |problem: Problem, message: &str| {
            if current() {
                self.set_status(|s| {
                    s.state = ConnState::Failed;
                    s.problem = Some(problem);
                    s.message = Some(message.to_owned());
                });
            }
        };
        self.set_status(|s| *s = Status { state: ConnState::Connecting, profile_id: Some(profile.id.clone()), ..Status::default() });
        if self.for_attempt(attempt, self.show_history(attempt)).await.is_none() {
            return abandoned();
        }

        let resolved = match self.for_attempt(attempt, Self::resolve(profile)).await {
            None => return abandoned(),
            Some(Ok(r)) => r,
            Some(Err(message)) => {
                failed(Problem::Setup { message: message.clone() }, &message);
                return Err(message);
            }
        };

        let mut tasks = Vec::new();
        #[cfg(mobile)]
        if let Some(TunnelPlan::Rust(mut rcfg)) = resolved.tunnel {
            let login = SshLogin::new(Arc::downgrade(self), profile);
            rcfg.prompts = Some(login.handler());
            let opened = self.for_attempt(attempt, blether_ssh::Tunnel::open(&rcfg)).await;
            login.end_run(opened.as_ref().is_some_and(Result::is_ok)).await;
            let Some(opened) = opened else { return abandoned() };
            let tunnel = opened.map_err(|e| {
                let problem = rust_tunnel_problem(&login, &e);
                let message = match &problem {
                    Problem::Setup { message } => message.clone(),
                    _ => e.to_string(),
                };
                failed(problem, &message);
                message
            })?;
            tasks.push(tokio::spawn(supervise_rust_tunnel(Arc::downgrade(self), attempt, tunnel, rcfg, login)));
        }
        #[cfg(mobile)]
        let resolved_tunnel: Option<TunnelConfig> = None;
        #[cfg(desktop)]
        let resolved_tunnel = resolved.tunnel.map(|TunnelPlan::Ssh(cfg)| cfg);
        if let Some(mut tcfg) = resolved_tunnel {
            let login = SshLogin::new(Arc::downgrade(self), profile);
            let program = self.askpass_program.lock().clone();
            // Without a helper (or its socket), ssh runs in batch mode as before.
            let server = program.and_then(|program| match AskpassServer::bind(&ssh::askpass_socket_for(&profile.id), login.handler()) {
                Ok(server) => {
                    tcfg.askpass = Some(server.askpass(program));
                    Some(server)
                }
                Err(e) => {
                    tracing::warn!("SSH password prompts unavailable: {e}");
                    None
                }
            });
            // Dropped when the attempt is replaced: ssh is ended with it.
            let opened = self.for_attempt(attempt, Tunnel::open(&tcfg)).await;
            login.end_run(opened.as_ref().is_some_and(Result::is_ok)).await;
            let Some(opened) = opened else { return abandoned() };
            let tunnel = opened.map_err(|e| {
                let message = ssh_error(&login, e);
                failed(Problem::Setup { message: message.clone() }, &message);
                message
            })?;
            tasks.push(tokio::spawn(supervise_tunnel(Arc::downgrade(self), attempt, tunnel, tcfg, login, server)));
        }

        // Installed under the lock, unless a disconnect or a newer connect came meanwhile.
        let mut active = self.active.lock().await;
        if !current() || self.closed.load(Ordering::SeqCst) {
            for t in &tasks {
                t.abort();
            }
            return Err(CONNECT_ABANDONED.to_owned());
        }
        let mut cfg = SessionConfig::new(resolved.endpoint, credentials);
        cfg.initial_lines = INITIAL_LINES;
        cfg.colors = Colors::Weechat;
        let names = self.mirrors().eager_names.clone();
        cfg.eager = Some(Eager { first: EAGER_FIRST, names, on_message: self.alerts_on_message(&profile.id) });
        cfg.ping_interval = self.ping_interval();
        let (session, rx) = Session::start(cfg);
        tasks.push(tokio::spawn(pump(Arc::downgrade(self), rx)));
        tasks.push(tokio::spawn(hotlist_reconciler(Arc::downgrade(self))));
        tasks.push(tokio::spawn(read_syncer(Arc::downgrade(self))));
        *active = Some(Active { session, tasks });
        Ok(())
    }

    /// Disconnect: the attempt in progress, if any, is abandoned at once, wherever it is.
    pub async fn disconnect(&self) {
        self.end(None).await;
    }

    /// Disconnect for good: this core never connects again ([`crate::connections::Connections::close`]),
    /// even when a connect asked for before is still on its way.
    pub async fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.disconnect().await;
    }

    /// End an attempt that cannot go on (its SSH sign-in given up), telling why; nothing when
    /// another attempt replaced it meanwhile.
    #[doc(hidden)]
    pub async fn give_up(&self, attempt: u64, profile_id: &str, problem: Problem) {
        if self.end(Some(attempt)).await && self.attempt.load(Ordering::SeqCst) == attempt + 1 {
            self.fail(profile_id, problem);
        }
    }

    /// The current connection attempt's number (for tests).
    #[doc(hidden)]
    pub fn attempt(&self) -> u64 {
        self.attempt.load(Ordering::SeqCst)
    }

    /// A new attempt: those before it are abandoned.
    fn next_attempt(&self) -> u64 {
        let attempt = self.attempt.fetch_add(1, Ordering::SeqCst) + 1;
        self.attempt_kick.notify_waiters();
        attempt
    }

    /// Resolves once `attempt` is no longer the current one.
    async fn superseded(&self, attempt: u64) {
        loop {
            let kicked = self.attempt_kick.notified();
            tokio::pin!(kicked);
            kicked.as_mut().enable();
            if self.attempt.load(Ordering::SeqCst) != attempt {
                return;
            }
            kicked.await;
        }
    }

    /// `step` of `attempt`, dropped (`None`) as soon as another attempt or a disconnect
    /// replaces it.
    pub(super) async fn for_attempt<T>(&self, attempt: u64, step: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::select! {
            out = step => Some(out),
            () = self.superseded(attempt) => None,
        }
    }

    /// Disconnect (`only`: if that attempt is still the current one; returns whether it was).
    async fn end(&self, only: Option<u64>) -> bool {
        // An attempt still signing in is abandoned, and a password typed for it forgotten.
        match only {
            Some(a) => {
                if self.attempt.compare_exchange(a, a + 1, Ordering::SeqCst, Ordering::SeqCst).is_err() {
                    return false;
                }
                self.attempt_kick.notify_waiters();
            }
            None => {
                self.next_attempt();
            }
        }
        // An attempt waiting for an SSH password ends now, without an answer.
        self.cancel_ssh_prompts();
        self.reset_secure(None);
        // Lines read meanwhile: tell WeeChat while there is a connection.
        self.flush_pending_read(None).await;
        self.typed_password.lock().take();
        let old = self.active.lock().await.take();
        let was_connected = old.is_some();
        drop(old);
        if was_connected {
            self.save_alerted();
        }
        // Also when it never connected: the history shown meanwhile, a status of connecting.
        let kept = {
            let state = self.state();
            was_connected || state.status != Status::default() || !state.model.buffer_ids().is_empty()
        };
        if kept {
            let model = self.fresh_model();
            let status = {
                let mut state = self.state();
                state.clear_connection(model);
                state.status.clone()
            };
            self.shell.emit(UiEvent::Status { status });
            self.emit_deltas(vec![Delta::Reset { buffers: vec![], version: None }]);
        }
        true
    }

    pub(super) async fn connection(&self) -> Result<weechat_api::Connection, String> {
        self.active.lock().await.as_ref().and_then(|a| a.session.connection()).ok_or_else(|| "not connected".to_owned())
    }

    /// Reconnecting: try again now instead of waiting for the next attempt.
    pub async fn retry_now(&self) {
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.retry_now();
        }
    }
}

/// A prompt shown to the user and where its answer goes (`None`: cancelled).
pub(super) type PendingPrompt = (SshPrompt, oneshot::Sender<Option<SshAnswer>>);

/// Endpoint plus any SSH tunnel that must live as long as the connection.
pub(super) struct Resolved {
    endpoint: Endpoint,
    tunnel: Option<TunnelPlan>,
}

/// How an SSH profile's tunnel is opened: the system's `ssh` (desktop), or Blether's own
/// (blether-ssh: Android has no ssh program).
pub(super) enum TunnelPlan {
    Ssh(TunnelConfig),
    #[cfg(mobile)]
    Rust(blether_ssh::Config),
}

/// The error of a connection attempt that a disconnect or another connect replaced.
pub const CONNECT_ABANDONED: &str = "connection abandoned";

pub(super) const SSH_CANCELLED: &str = "SSH login cancelled";

/// What to tell the user when the tunnel did not open.
pub(super) fn ssh_error(login: &SshLogin, e: weechat_local::Error) -> String {
    if login.cancelled() {
        return SSH_CANCELLED.to_owned();
    }
    let message = e.to_string();
    if message.contains("Host key verification failed") {
        format!("{message}\nThe server's host key is not known yet: connect once with ssh in a terminal to check and accept it.")
    } else {
        message
    }
}

/// Re-open the SSH tunnel whenever ssh exits (the session keeps retrying the socket).
/// `login` and `_askpass` answer ssh's prompts for as long as the connection lives.
pub(super) async fn supervise_tunnel(
    core: std::sync::Weak<Core>,
    attempt: u64,
    mut tunnel: Tunnel,
    cfg: TunnelConfig,
    login: Arc<SshLogin>,
    _askpass: Option<AskpassServer>,
) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let err = tunnel.wait_exit().await;
        // Drop the dead tunnel before opening a new one on the same socket path.
        drop(tunnel);
        if let Some(c) = core.upgrade() {
            c.set_status(|s| s.message = Some(format!("SSH tunnel closed: {err}")));
        } else {
            return;
        }
        tunnel = loop {
            tokio::time::sleep(backoff).await;
            let opened = Tunnel::open(&cfg).await;
            login.end_run(opened.is_ok()).await;
            match opened {
                Ok(t) => {
                    backoff = Duration::from_secs(1);
                    break t;
                }
                Err(e) => {
                    backoff = (backoff * 2).min(Duration::from_secs(60));
                    let Some(c) = core.upgrade() else { return };
                    if login.cancelled() {
                        // Asking again every few seconds would be worse: give up. On a task of
                        // its own (the disconnect ends this one), for this attempt only.
                        let id = login.profile_id.clone();
                        tokio::spawn(async move { c.give_up(attempt, &id, Problem::Setup { message: SSH_CANCELLED.to_owned() }).await });
                        return;
                    }
                    c.set_status(|s| s.message = Some(format!("SSH: {}", ssh_error(&login, e))));
                }
            }
        };
    }
}

/// What the user is told when Blether's own SSH tunnel did not open (Android).
#[cfg(mobile)]
pub(super) fn rust_tunnel_problem(login: &SshLogin, e: &blether_ssh::Error) -> Problem {
    use blether_ssh::Error;
    match e {
        Error::UnknownHostKey(fingerprint) => Problem::UnknownHostKey { fingerprint: fingerprint.clone() },
        Error::HostKeyChanged { .. } => {
            Problem::Setup { message: format!("{e}. If the server's key really changed, edit the connection to confirm the new one.") }
        }
        _ if login.cancelled() => Problem::Setup { message: SSH_CANCELLED.to_owned() },
        Error::Cancelled => Problem::Setup { message: SSH_CANCELLED.to_owned() },
        _ => Problem::Setup { message: e.to_string() },
    }
}

/// Reopen Blether's own SSH tunnel when it drops (Android), as [`supervise_tunnel`] does for
/// the desktop's; a refused host key or a cancelled sign-in ends the connection.
#[cfg(mobile)]
pub(super) async fn supervise_rust_tunnel(
    core: std::sync::Weak<Core>,
    attempt: u64,
    mut tunnel: blether_ssh::Tunnel,
    cfg: blether_ssh::Config,
    login: Arc<SshLogin>,
) {
    let Some(mut network) = core.upgrade().map(|c| c.network.subscribe()) else { return };
    let mut backoff = Duration::from_secs(1);
    // Reopen without waiting: the network changed, so the old session is gone for sure.
    let mut now = false;
    loop {
        let err = tokio::select! {
            e = tunnel.wait_exit() => e,
            _ = network.changed() => {
                now = true;
                "the network changed".to_owned()
            }
        };
        drop(tunnel);
        if let Some(c) = core.upgrade() {
            c.set_status(|s| s.message = Some(format!("SSH tunnel closed: {err}")));
        } else {
            return;
        }
        tunnel = loop {
            if !std::mem::take(&mut now) {
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = network.changed() => backoff = Duration::from_secs(1),
                }
            }
            // A network that changes meanwhile (the old one gone) starts over at once.
            let opened = tokio::select! {
                opened = blether_ssh::Tunnel::open(&cfg) => opened,
                _ = network.changed() => {
                    login.end_run(false).await;
                    now = true;
                    continue;
                }
            };
            login.end_run(opened.is_ok()).await;
            match opened {
                Ok(t) => {
                    backoff = Duration::from_secs(1);
                    // The relay connection waits between attempts too: through the new
                    // tunnel, now.
                    if let Some(c) = core.upgrade() {
                        c.retry_now().await;
                    }
                    break t;
                }
                Err(e) => {
                    backoff = (backoff * 2).min(Duration::from_secs(60));
                    let Some(c) = core.upgrade() else { return };
                    // Asking again every few seconds would not help these: give up.
                    use blether_ssh::Error as E;
                    let fatal = login.cancelled()
                        || matches!(
                            e,
                            E::UnknownHostKey(_)
                                | E::HostKeyChanged { .. }
                                | E::Cancelled
                                | E::Auth(_)
                                | E::KeyRefused(_)
                                | E::KeyNeeded(_)
                                | E::Key(_)
                        );
                    if fatal {
                        let problem = rust_tunnel_problem(&login, &e);
                        let id = login.profile_id.clone();
                        tokio::spawn(async move { c.give_up(attempt, &id, problem).await });
                        return;
                    }
                    c.set_status(|s| s.message = Some(format!("SSH: {e}")));
                }
            }
        };
    }
}

/// The proxy previews and uploads go through while `profile` is open: its relay's (G23). One
/// that cannot be read blocks them rather than letting them go direct.
pub fn media_proxy(profile: &Profile) -> Option<String> {
    match &profile.target {
        Target::Remote { proxy, .. } => {
            proxy.as_deref().filter(|p| !p.trim().is_empty()).map(|p| Proxy::parse(p).map_or_else(|_| "socks5h://0.0.0.0:9".into(), |p| p.url()))
        }
        _ => None,
    }
}

/// Build credentials for a profile from stored secrets plus an optional typed TOTP code.
pub fn credentials(profile: &Profile, password: String, totp_code: Option<String>) -> Credentials {
    let totp = match (totp_code.filter(|c| !c.trim().is_empty()), profile.has_totp_secret) {
        (Some(code), _) => Totp::Code(code),
        (None, true) => crate::secrets::get(&profile.id, crate::secrets::Kind::TotpSecret).map_or(Totp::None, Totp::Secret),
        (None, false) => Totp::None,
    };
    Credentials { password, totp }
}
