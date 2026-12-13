//! Answers `ssh`'s password and passphrase prompts for one SSH connection.
//!
//! For each prompt, in order:
//! 1. the answer typed earlier in this connection (so tunnel reconnects do not ask again),
//! 2. the secret saved in the keyring,
//! 3. the user, through a pop-up ([`Core::ask_ssh`]).
//!
//! The same prompt coming back within one ssh run means the last answer was rejected: the
//! user is asked again (`retry`), and a rejected saved secret is not used again. A secret the
//! user chose to save is written only after the tunnel opens, so a wrong one is never kept.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use serde::Serialize;
use weechat_local::ssh::askpass::{Handler, Prompt, PromptKind};

use crate::core::Core;
use crate::secrets::{self, Backend, Kind};
use crate::settings::{Profile, Target};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SshPromptKind {
    Password,
    Passphrase,
    /// Another question (e.g. a one-time code): never saved or reused.
    Other,
}

impl SshPromptKind {
    fn secret_kind(self) -> Option<Kind> {
        match self {
            SshPromptKind::Password => Some(Kind::SshPassword),
            SshPromptKind::Passphrase => Some(Kind::SshPassphrase),
            SshPromptKind::Other => None,
        }
    }
}

/// A question for the user, shown as a pop-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SshPrompt {
    pub id: u64,
    pub profile_id: String,
    pub profile_name: String,
    /// The SSH destination (`me@server` or a `Host` alias).
    pub destination: String,
    pub kind: SshPromptKind,
    /// The prompt as ssh wrote it.
    pub text: String,
    /// The key file, for passphrases.
    pub key: Option<String>,
    /// The previous answer (typed or saved) was not accepted.
    pub retry: bool,
    /// Whether "save" is offered (passwords and passphrases).
    pub can_save: bool,
    /// Where a saved answer would go.
    pub storage: Backend,
}

/// The user's answer to an [`SshPrompt`].
#[derive(Debug, Clone)]
pub struct SshAnswer {
    pub secret: String,
    pub save: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Typed,
    Saved,
}

/// One question: its kind and, for passphrases, the key file.
type Slot = (SshPromptKind, String);

#[derive(Default)]
struct State {
    /// Answers typed in this connection.
    typed: HashMap<Slot, String>,
    /// What was answered to each question in the current ssh run.
    run: HashMap<Slot, Source>,
    /// Typed answers to save once the tunnel is open.
    to_save: HashMap<Kind, String>,
    /// Saved secrets that were rejected: not used again, and removed once the tunnel opens
    /// without them.
    stale: HashSet<Kind>,
    /// The user cancelled a prompt: answer nothing more, stop reconnecting.
    cancelled: bool,
    /// Prompts shown now.
    open: Vec<u64>,
}

pub struct SshLogin {
    core: Weak<Core>,
    pub profile_id: String,
    profile_name: String,
    destination: String,
    state: Mutex<State>,
}

impl SshLogin {
    pub fn new(core: Weak<Core>, profile: &Profile) -> Arc<SshLogin> {
        let destination = match &profile.target {
            Target::Ssh { destination, .. } => destination.clone(),
            _ => String::new(),
        };
        Arc::new(SshLogin {
            core,
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            destination,
            state: Mutex::default(),
        })
    }

    /// The handler for the tunnel's [`weechat_local::ssh::askpass::AskpassServer`].
    pub fn handler(self: &Arc<Self>) -> Handler {
        let me = Arc::downgrade(self);
        Arc::new(move |prompt| {
            let me = me.clone();
            Box::pin(async move {
                match me.upgrade() {
                    Some(me) => me.answer(prompt).await,
                    None => None,
                }
            })
        })
    }

    pub fn cancelled(&self) -> bool {
        self.state.lock().unwrap().cancelled
    }

    async fn answer(&self, prompt: Prompt) -> Option<String> {
        let (kind, key) = match prompt.kind {
            PromptKind::Passphrase { key } => (SshPromptKind::Passphrase, Some(key).filter(|k| !k.is_empty())),
            PromptKind::Password => (SshPromptKind::Password, None),
            _ => (SshPromptKind::Other, None),
        };
        let slot: Slot = (kind, if kind == SshPromptKind::Other { prompt.text.clone() } else { key.clone().unwrap_or_default() });
        let secret_kind = kind.secret_kind();

        let (retry, use_saved) = {
            let mut st = self.state.lock().unwrap();
            if st.cancelled {
                return None;
            }
            let retry = match st.run.get(&slot).copied() {
                Some(Source::Saved) => {
                    st.stale.extend(secret_kind);
                    true
                }
                Some(Source::Typed) => {
                    st.typed.remove(&slot);
                    if let Some(k) = secret_kind {
                        st.to_save.remove(&k);
                    }
                    true
                }
                None => false,
            };
            if !retry && let Some(t) = st.typed.get(&slot).cloned() {
                st.run.insert(slot, Source::Typed);
                return Some(t);
            }
            (retry, secret_kind.filter(|k| !retry && !st.stale.contains(k)))
        };

        if let Some(k) = use_saved {
            let id = self.profile_id.clone();
            if let Some(saved) = blocking(move || secrets::get(&id, k)).await.flatten() {
                self.state.lock().unwrap().run.insert(slot, Source::Saved);
                return Some(saved);
            }
        }

        let core = self.core.upgrade()?;
        let storage = blocking(secrets::probe).await.unwrap_or(Backend::File);
        let (id, rx) = core.ask_ssh(|id| SshPrompt {
            id,
            profile_id: self.profile_id.clone(),
            profile_name: self.profile_name.clone(),
            destination: self.destination.clone(),
            kind,
            text: prompt.text.clone(),
            key,
            retry,
            can_save: secret_kind.is_some(),
            storage,
        });
        drop(core);
        self.state.lock().unwrap().open.push(id);
        let answer = rx.await;
        let mut st = self.state.lock().unwrap();
        st.open.retain(|&o| o != id);
        match answer {
            // The prompt was withdrawn (ssh gave up or the connection ended).
            Err(_) => None,
            Ok(None) => {
                st.cancelled = true;
                None
            }
            Ok(Some(a)) => {
                st.run.insert(slot.clone(), Source::Typed);
                if let Some(k) = secret_kind {
                    st.typed.insert(slot, a.secret.clone());
                    if a.save {
                        st.to_save.insert(k, a.secret.clone());
                    }
                }
                Some(a.secret)
            }
        }
    }

    /// One ssh run ended (the tunnel opened, or ssh failed). Withdraws open prompts and, if
    /// it opened, saves what the user asked to save and drops rejected saved secrets.
    pub async fn end_run(&self, opened: bool) {
        let (open, save, forget) = {
            let mut st = self.state.lock().unwrap();
            st.run.clear();
            let open = std::mem::take(&mut st.open);
            if !opened {
                (open, HashMap::new(), Vec::new())
            } else {
                let save = std::mem::take(&mut st.to_save);
                let forget: Vec<Kind> = st.stale.iter().copied().filter(|k| !save.contains_key(k)).collect();
                // A rejected secret replaced by a new one is fine again.
                st.stale.retain(|k| !save.contains_key(k));
                (open, save, forget)
            }
        };
        let core = self.core.upgrade();
        if let Some(c) = &core {
            c.withdraw_ssh_prompts(&open);
        }
        if save.is_empty() && forget.is_empty() {
            return;
        }
        let id = self.profile_id.clone();
        let has_secret = blocking(move || {
            for (k, v) in &save {
                if let Err(e) = secrets::set(&id, *k, v) {
                    tracing::warn!("cannot save SSH secret: {e}");
                }
            }
            for k in forget {
                secrets::delete_kind(&id, k);
            }
            [Kind::SshPassword, Kind::SshPassphrase].into_iter().any(|k| secrets::get(&id, k).is_some())
        })
        .await;
        if let (Some(c), Some(has)) = (core, has_secret) {
            c.ssh_secret_saved(&self.profile_id, has);
        }
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(f).await.ok()
}
