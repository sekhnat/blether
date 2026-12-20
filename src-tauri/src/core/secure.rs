//! WeeChat's secured data (`/secure`) left encrypted: WeeChat started without its passphrase
//! (`weechat-headless` never asks for one), so the passwords kept there are missing until
//! `/secure decrypt <passphrase>`. Blether asks for the passphrase and runs that.
//!
//! The relay tells nothing about it (no info, hdata or option says so, and `${sec.data.x}`
//! of an encrypted entry is empty, as of one that does not exist), so it is read from what
//! WeeChat writes in its core buffer:
//! - the lines kept there, after each sync: WeeChat's notice at startup, or a later decrypt;
//! - once per connection, while on screen, when they tell nothing: a probe, `/secure decrypt`
//!   with a passphrase that cannot be right, which WeeChat answers either way (one line);
//! - new lines, as they come: an operation refused while data is still encrypted, or the
//!   user decrypting in WeeChat itself.
//!
//! WeeChat translates these messages: in another language, its notice is still recognised by
//! the commands it names, and an answer to Blether's own `/secure decrypt` by its prefix (an
//! error, or none).

use super::*;
use crate::secrets::{self, Backend, Kind};

/// Asks for WeeChat's `/secure` passphrase: shown as a pop-up, answered with
/// [`Core::answer_secure_prompt`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SecurePrompt {
    pub id: u64,
    pub profile_id: String,
    pub profile_name: String,
    /// The passphrase saved for the profile was tried, and WeeChat did not take it (it was
    /// removed).
    pub retry: bool,
    /// Where a passphrase to remember would be kept.
    pub storage: Backend,
}

/// Whether WeeChat's secured data is still encrypted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secured {
    Locked,
    Unlocked,
}

/// WeeChat's messages (core-secure.c, core-secure-config.c, core-command.c) when data stays
/// encrypted…
const LOCKED: &[&str] = &[
    "Passphrase is not set, unable to decrypt data",
    "Wrong passphrase, unable to decrypt data",
    "To recover your secured data, you can use /secure decrypt",
    "You must decrypt data still encrypted",
    "because there is still encrypted data",
    "because there are still encrypted data",
    "Failed to decrypt data",
];
/// …and when there is none (any more).
const UNLOCKED: &[&str] = &["Encrypted data has been successfully decrypted", "All encrypted data has been deleted", "There is no encrypted data"];

/// What a core-buffer line (colours stripped) says about the secured data, if anything.
pub fn classify(message: &str) -> Option<Secured> {
    if LOCKED.iter().any(|m| message.contains(m)) {
        Some(Secured::Locked)
    } else if UNLOCKED.iter().any(|m| message.contains(m)) {
        Some(Secured::Unlocked)
    } else if message.contains("/secure decrypt") && message.contains("/help secure") {
        // WeeChat's notices in another language name the commands (its help does not name
        // them together this way).
        Some(Secured::Locked)
    } else {
        None
    }
}

/// What the newest of the lines that tell anything says.
pub fn scan<'a>(lines: impl DoubleEndedIterator<Item = &'a weechat_api::Line>) -> Option<Secured> {
    lines.rev().find_map(|l| classify(&weechat_model::color::strip(&l.message)))
}

/// WeeChat's answer to Blether's `/secure decrypt`: by its text, else (in another language)
/// by its prefix: an error, or none.
pub fn reply(prefix: &str, message: &str) -> Secured {
    classify(message).unwrap_or(if prefix.trim().is_empty() { Secured::Unlocked } else { Secured::Locked })
}

/// How long WeeChat has to answer a `/secure decrypt`.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// After a line that tells nothing, how long a line that does may still come.
const REPLY_SETTLE: Duration = Duration::from_millis(800);


/// The secured data, for the connection ([`Core::secure`]).
#[derive(Default)]
pub(super) struct SecureState {
    /// The profile connected to: id and name.
    profile: Option<(String, String)>,
    /// What is known now.
    known: Option<Secured>,
    /// The probe ran on this connection.
    probed: bool,
    /// A check is running.
    checking: bool,
    /// The passphrase saved for the profile was tried since the data was last decrypted (so
    /// once more after WeeChat restarts).
    tried_saved: bool,
    /// "Not now": not asked again on this connection, unless WeeChat refuses something.
    dismissed: bool,
    prompt: Option<SecurePrompt>,
    /// Waiting for WeeChat's answer to a `/secure decrypt`: its core buffer's new lines
    /// (prefix and message, colours stripped).
    waiters: Vec<mpsc::UnboundedSender<(String, String)>>,
}

impl SecureState {
    /// Whether the saved passphrase is to be tried now: once, until the data is decrypted.
    fn try_saved(&mut self) -> bool {
        !std::mem::replace(&mut self.tried_saved, true)
    }

    /// The saved passphrase could not be tried (WeeChat did not answer, the connection
    /// dropped): it is tried at the next lock, not the prompt shown instead.
    fn saved_not_tried(&mut self) {
        self.tried_saved = false;
    }
}

impl Core {
    /// Keep WeeChat's passphrase for the connection's profile (it was changed from Blether), or
    /// forget it (`None`).
    pub(super) async fn remember_passphrase(&self, passphrase: Option<String>) -> Result<(), String> {
        let profile = self.secure().profile.as_ref().map(|p| p.0.clone()).ok_or("not connected")?;
        let id = profile.clone();
        let saved = passphrase.is_some();
        tokio::task::spawn_blocking(move || match passphrase {
            Some(pw) => secrets::set(&id, Kind::WeechatPassphrase, &pw).map(|_| ()),
            None => {
                secrets::delete_kind(&id, Kind::WeechatPassphrase);
                Ok(())
            }
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        self.shell.secure_passphrase_saved(&profile, saved);
        Ok(())
    }

    fn secure(&self) -> parking_lot::MutexGuard<'_, SecureState> {
        self.secure.lock()
    }

    /// A new connection (`Some(profile)`), or none: forget what was known, and close the
    /// pop-up.
    pub(super) fn reset_secure(&self, profile: Option<&Profile>) {
        let old = std::mem::replace(
            &mut *self.secure(),
            SecureState { profile: profile.map(|p| (p.id.clone(), p.name.clone())), ..SecureState::default() },
        );
        if let Some(p) = old.prompt {
            self.shell.emit(UiEvent::SecurePromptDone { id: p.id });
        }
    }

    /// The pop-up shown now (for a UI that attaches late).
    pub fn secure_prompt(&self) -> Option<SecurePrompt> {
        self.secure().prompt.clone()
    }

    /// After a sync: what the core buffer's lines say, else (once) the probe.
    pub(super) fn secure_synced(self: &Arc<Self>, buffers: &[weechat_api::Buffer]) {
        let scanned = buffers.iter().find(|b| b.name == CORE).and_then(|b| b.lines.as_deref()).and_then(|l| scan(l.iter()));
        tokio::spawn(self.clone().check_secure(scanned));
    }

    /// Back on screen: the probe skipped off screen runs now.
    pub(super) fn secure_on_screen(self: &Arc<Self>) {
        let due = {
            let s = self.secure();
            s.profile.is_some() && s.known.is_none() && !s.probed
        };
        if due && self.state().status.state == ConnState::Connected {
            tokio::spawn(self.clone().check_secure(None));
        }
    }

    async fn check_secure(self: Arc<Self>, scanned: Option<Secured>) {
        let probe = {
            let mut s = self.secure();
            if s.checking {
                return;
            }
            let probe = scanned.is_none() && !s.probed && !self.off_screen.load(Ordering::Relaxed);
            if scanned.is_none() && !probe {
                return;
            }
            s.checking = true;
            s.probed |= probe;
            probe
        };
        let found = match scanned {
            Some(s) => Some(s),
            // A passphrase that cannot be right: WeeChat says either that it is wrong, or that
            // there is nothing to decrypt.
            None if probe => {
                // Random, so that it is no one's passphrase (any other text would do, if not).
                let token = crate::settings::random_token(12).unwrap_or_else(|_| "Qx7-not-a-passphrase-0f3".into());
                let command = format!("/secure decrypt blether-probe-{token}");
                match self.ask_core(&command).await {
                    Ok(r) => Some(r),
                    Err(e) => {
                        tracing::debug!("secured data not checked: {e}");
                        None
                    }
                }
            }
            None => None,
        };
        match found {
            Some(Secured::Locked) => self.secure_locked(false).await,
            Some(Secured::Unlocked) => self.secure_unlocked(),
            None => {}
        }
        self.secure().checking = false;
    }

    /// New lines in WeeChat's core buffer, as they come: to whoever waits for an answer, else
    /// read for what they say. Returns the lines given to a waiter: answers to Blether's own
    /// commands, which change nothing else.
    pub(super) fn secure_lines(self: &Arc<Self>, events: &[Event]) -> Vec<(BufferId, weechat_api::LineId)> {
        let mut answers = Vec::new();
        let Some(core_id) = self.state().model.find_by_name(CORE) else { return answers };
        for ev in events {
            let Event::LineAdded { buffer_id, line } = ev else { continue };
            if *buffer_id != core_id {
                continue;
            }
            let prefix = weechat_model::color::strip(&line.prefix);
            let message = weechat_model::color::strip(&line.message);
            let waited = {
                let mut s = self.secure();
                s.waiters.retain(|w| w.send((prefix.clone(), message.clone())).is_ok());
                !s.waiters.is_empty()
            };
            if waited {
                answers.push((*buffer_id, line.id));
                continue;
            }
            match classify(&message) {
                Some(Secured::Locked) => {
                    // WeeChat refused something (Blether's IRC setup, or the user): ask again,
                    // "Not now" or not.
                    self.secure().dismissed = false;
                    let core = self.clone();
                    tokio::spawn(async move { core.secure_locked(false).await });
                }
                Some(Secured::Unlocked) => self.secure_unlocked(),
                None => {}
            }
        }
        answers
    }

    fn secure_unlocked(&self) {
        let prompt = {
            let mut s = self.secure();
            s.known = Some(Secured::Unlocked);
            s.tried_saved = false;
            s.prompt.take()
        };
        if let Some(p) = prompt {
            self.shell.emit(UiEvent::SecurePromptDone { id: p.id });
        }
    }

    /// The data is encrypted: decrypt it with the passphrase saved (the first time), else ask.
    async fn secure_locked(self: &Arc<Self>, retry: bool) {
        let (profile, saved) = {
            let mut s = self.secure();
            s.known = Some(Secured::Locked);
            let Some(profile) = s.profile.clone() else { return };
            let saved = s.try_saved();
            (profile, saved)
        };
        let mut retry = retry;
        if saved {
            let id = profile.0.clone();
            if let Some(pw) = tokio::task::spawn_blocking(move || secrets::get(&id, Kind::WeechatPassphrase)).await.ok().flatten() {
                match self.decrypt(&pw).await {
                    Ok(Secured::Unlocked) => {
                        self.secure_unlocked();
                        return;
                    }
                    Ok(Secured::Locked) => {
                        // Not this WeeChat's passphrase (any more): not tried again.
                        let id = profile.0.clone();
                        let _ = tokio::task::spawn_blocking(move || secrets::delete_kind(&id, Kind::WeechatPassphrase)).await;
                        self.shell.secure_passphrase_saved(&profile.0, false);
                        retry = true;
                    }
                    Err(e) => {
                        tracing::warn!("decrypting WeeChat's secured data: {e}");
                        self.secure().saved_not_tried();
                        return;
                    }
                }
            }
        }
        let storage = tokio::task::spawn_blocking(secrets::probe).await.unwrap_or(Backend::File);
        let prompt = {
            let mut s = self.secure();
            if s.dismissed || s.prompt.is_some() || s.profile.as_ref() != Some(&profile) {
                return;
            }
            let id = self.next_prompt.fetch_add(1, Ordering::Relaxed);
            let p = SecurePrompt { id, profile_id: profile.0, profile_name: profile.1, retry, storage };
            s.prompt = Some(p.clone());
            p
        };
        self.shell.emit(UiEvent::SecurePrompt { prompt });
    }

    /// The user's answer: `None` is "Not now"; a passphrase WeeChat refuses is an error, and
    /// the pop-up stays. One WeeChat takes is saved if asked to.
    pub async fn answer_secure_prompt(self: &Arc<Self>, id: u64, passphrase: Option<String>, save: bool) -> Result<(), String> {
        let profile = {
            let s = self.secure();
            match (&s.prompt, &s.profile) {
                (Some(p), Some(profile)) if p.id == id => profile.0.clone(),
                _ => return Err("WeeChat no longer asks for it.".into()),
            }
        };
        let Some(pw) = passphrase else {
            let prompt = {
                let mut s = self.secure();
                s.dismissed = true;
                s.prompt.take()
            };
            if let Some(p) = prompt {
                self.shell.emit(UiEvent::SecurePromptDone { id: p.id });
            }
            return Ok(());
        };
        if pw.is_empty() || pw.chars().any(char::is_control) {
            return Err("The passphrase cannot be empty or hold line breaks.".into());
        }
        // `/secure decrypt -discard` deletes the encrypted data.
        if pw.trim() == "-discard" {
            return Err("That is WeeChat's option to delete the encrypted data, not a passphrase.".into());
        }
        match self.decrypt(&pw).await? {
            Secured::Locked => Err("WeeChat did not accept this passphrase.".into()),
            Secured::Unlocked => {
                if save {
                    let stored = tokio::task::spawn_blocking({
                        let profile = profile.clone();
                        move || secrets::set(&profile, Kind::WeechatPassphrase, &pw)
                    })
                    .await
                    .map_err(|e| e.to_string())?;
                    match stored {
                        Ok(_) => self.shell.secure_passphrase_saved(&profile, true),
                        Err(e) => tracing::warn!("saving WeeChat's passphrase: {e}"),
                    }
                }
                self.secure_unlocked();
                Ok(())
            }
        }
    }

    /// `/secure decrypt <passphrase>`, and what WeeChat answers.
    async fn decrypt(&self, passphrase: &str) -> Result<Secured, String> {
        self.ask_core(&format!("/secure decrypt {passphrase}")).await
    }

    /// Run a `/secure` command on the core buffer and read WeeChat's answer there. The
    /// command is never logged: it holds a passphrase.
    async fn ask_core(&self, command: &str) -> Result<Secured, String> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        self.secure().waiters.push(tx);
        let sent = self.run_commands(CORE, &[command.to_owned()]).await;
        let answer = async {
            sent?;
            let deadline = tokio::time::Instant::now() + REPLY_TIMEOUT;
            let mut first: Option<(String, String)> = None;
            loop {
                // Once a line came, one that tells more may follow it closely.
                let until = if first.is_some() { deadline.min(tokio::time::Instant::now() + REPLY_SETTLE) } else { deadline };
                match tokio::time::timeout_at(until, rx.recv()).await {
                    Ok(Some((prefix, message))) => {
                        if let Some(s) = classify(&message) {
                            return Ok(s);
                        }
                        first.get_or_insert((prefix, message));
                    }
                    Ok(None) => return Err("disconnected".to_owned()),
                    Err(_) => {
                        return first.map(|(p, m)| reply(&p, &m)).ok_or_else(|| "WeeChat did not answer".to_owned());
                    }
                }
            }
        }
        .await;
        drop(rx);
        self.secure().waiters.retain(|w| !w.is_closed());
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The saved passphrase is tried once per lock until it decrypts or is refused; one WeeChat
    /// did not answer is tried again at the next lock.
    #[test]
    fn a_saved_passphrase_not_answered_is_tried_again() {
        let mut s = SecureState::default();
        assert!(s.try_saved());
        assert!(!s.try_saved(), "refused: the prompt instead");
        s.saved_not_tried();
        assert!(s.try_saved());
    }

    fn line(message: &str) -> weechat_api::Line {
        weechat_api::Line { message: message.into(), ..Default::default() }
    }

    #[test]
    fn weechats_messages_tell_locked_from_unlocked() {
        for m in [
            "Passphrase is not set, unable to decrypt data \"libera\"",
            "Wrong passphrase, unable to decrypt data \"relay\"",
            "To recover your secured data, you can use /secure decrypt (see /help secure)",
            "You must decrypt data still encrypted before doing any operation on secured data or passphrase",
            "Unable to reload file sec.conf because there is still encrypted data (use /secure decrypt, see /help secure)",
            "Option sec.crypt.cipher cannot be changed because there are still encrypted data",
            "Failed to decrypt data: wrong passphrase?",
            "Failed to decrypt data \"x\": hash algorithm \"sha512\" is not available (libgcrypt version is too old?)",
        ] {
            assert_eq!(classify(m), Some(Secured::Locked), "{m}");
        }
        for m in ["Encrypted data has been successfully decrypted", "All encrypted data has been deleted", "There is no encrypted data"] {
            assert_eq!(classify(m), Some(Secured::Unlocked), "{m}");
        }
        assert_eq!(classify("Welcome to WeeChat"), None);
    }

    #[test]
    fn another_language_is_known_by_the_commands_named() {
        let fr = "Pour récupérer vos données sécurisées, vous pouvez utiliser /secure decrypt (voir /help secure)";
        assert_eq!(classify(fr), Some(Secured::Locked));
        // `/help secure` alone lists `decrypt` apart from `/secure`.
        assert_eq!(classify("/secure  passphrase <passphrase>|-delete"), None);
        assert_eq!(classify("        decrypt <passphrase>|-discard"), None);
        // An answer to Blether's own command: by its prefix.
        assert_eq!(reply("=!=", "Échec du déchiffrement"), Secured::Locked);
        assert_eq!(reply("", "Les données ont été déchiffrées"), Secured::Unlocked);
        assert_eq!(reply("=!=", "There is no encrypted data"), Secured::Unlocked);
    }

    #[test]
    fn the_newest_line_that_tells_decides() {
        let notice = line("\u{19}F02To recover your secured data, you can use /secure decrypt (see /help secure)");
        let done = line("Encrypted data has been successfully decrypted");
        let other = line("Plugins loaded: irc, relay");
        assert_eq!(scan([&notice, &other].into_iter()), Some(Secured::Locked));
        assert_eq!(scan([&notice, &done, &other].into_iter()), Some(Secured::Unlocked));
        assert_eq!(scan([&other].into_iter()), None);
    }
}
