//! Saving a connection profile with its secrets. A secret is replaced before the settings are
//! saved, and put back if they cannot be; one to forget is removed only once they are saved:
//! a failure leaves the profile as it was, with every secret it had.

use parking_lot::Mutex;
use serde::Deserialize;

use crate::secrets::{self, Kind};
use crate::settings::{self, Profile, Settings, Target};

/// A profile as the connection form sends it.
#[derive(Debug, Clone, Deserialize)]
pub struct ProfileInput {
    pub id: Option<String>,
    pub name: String,
    pub target: Target,
    #[serde(default = "yes")]
    pub remember_password: bool,
}

fn yes() -> bool {
    true
}

/// Whether a profile's password is kept (a managed WeeChat's always is).
pub fn remembers_password(profile: &Profile) -> bool {
    profile.remember_password || matches!(profile.target, Target::Managed { .. })
}

/// Save `input` (a new profile if it has no id) with its secrets: `password` and
/// `totp_secret` when given (an empty TOTP secret forgets the one saved), the SSH secrets
/// forgotten with `forget_ssh_secret`. Runs keyring calls: never on the async runtime.
pub fn save(
    settings: &Mutex<Settings>,
    input: ProfileInput,
    password: Option<String>,
    totp_secret: Option<String>,
    forget_ssh_secret: Option<bool>,
) -> Result<Profile, String> {
    let (id, existing) = {
        let settings = settings.lock();
        let id = match input.id {
            Some(id) => id,
            None => settings::random_token(9)?,
        };
        let existing = settings.profile(&id).cloned();
        (id, existing)
    };
    let mut p = Profile {
        id: id.clone(),
        name: input.name.trim().to_owned(),
        target: input.target,
        has_totp_secret: existing.as_ref().is_some_and(|e| e.has_totp_secret),
        remember_password: input.remember_password,
        has_ssh_secret: existing.as_ref().is_some_and(|e| e.has_ssh_secret),
        has_secure_passphrase: existing.as_ref().is_some_and(|e| e.has_secure_passphrase),
        onboarded: existing.as_ref().is_some_and(|e| e.onboarded),
        history: existing.as_ref().is_some_and(|e| e.history),
    };
    // A proxy is checked here, so a typo shows in the form (empty: none).
    if let Target::Remote { proxy, .. } = &mut p.target {
        *proxy = proxy.as_deref().map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned);
        if let Some(x) = proxy.as_deref() {
            weechat_api::Proxy::parse(x)?;
        }
    }
    let totp_secret = totp_secret.as_deref().map(str::trim);
    // Checked before anything is written.
    if let Some(secret) = totp_secret.filter(|s| !s.is_empty()) {
        weechat_api::auth::totp_code(secret, 0).map_err(|e| e.to_string())?;
    }
    // Keep a pinned certificate when the URL did not change.
    if let (Some(Profile { target: Target::Remote { url: old_url, pinned_cert: Some(pin), .. }, .. }), Target::Remote { url, pinned_cert, .. }) =
        (&existing, &mut p.target)
        && old_url == url
        && pinned_cert.is_none()
    {
        *pinned_cert = Some(pin.clone());
    }

    // What is replaced, to put back if the settings cannot be saved; what goes, once they are.
    let mut replaced: Vec<(Kind, Option<String>)> = Vec::new();
    let mut forget: Vec<Kind> = Vec::new();
    let undo = |replaced: Vec<(Kind, Option<String>)>| {
        for (kind, old) in replaced.into_iter().rev() {
            secrets::restore(&id, kind, old);
        }
    };
    let written = (|| {
        if !remembers_password(&p) {
            // Never written; any password stored earlier is removed.
            forget.push(Kind::Password);
        } else if let Some(pw) = password.as_deref().filter(|p| !p.is_empty()) {
            replaced.push((Kind::Password, secrets::replace(&id, Kind::Password, pw)?));
        }
        match totp_secret {
            Some("") => {
                forget.push(Kind::TotpSecret);
                p.has_totp_secret = false;
            }
            Some(secret) => {
                replaced.push((Kind::TotpSecret, secrets::replace(&id, Kind::TotpSecret, secret)?));
                p.has_totp_secret = true;
            }
            None => {}
        }
        #[cfg(mobile)]
        crate::mobile::keep_ssh_key(&id, &p.target)?;
        Ok::<(), String>(())
    })();
    if let Err(e) = written {
        undo(replaced);
        return Err(e);
    }
    if p.has_ssh_secret && (forget_ssh_secret == Some(true) || !matches!(p.target, Target::Ssh { .. })) {
        forget.extend([Kind::SshPassword, Kind::SshPassphrase]);
        p.has_ssh_secret = false;
    }
    {
        let mut settings = settings.lock();
        // A /secure passphrase saved or forgotten meanwhile stays so.
        if let Some(now) = settings.profile(&id) {
            p.has_secure_passphrase = now.has_secure_passphrase;
        }
        // An SSH secret saved meanwhile (a connection in progress) stays known.
        if let Some(now) = settings.profile(&id)
            && !matches!(forget_ssh_secret, Some(true))
            && matches!(p.target, Target::Ssh { .. })
        {
            p.has_ssh_secret |= now.has_ssh_secret;
        }
        let before = settings.clone();
        settings.upsert(p.clone());
        if let Err(e) = settings.save() {
            *settings = before;
            drop(settings);
            undo(replaced);
            return Err(format!("cannot save the settings: {e}"));
        }
    }
    for kind in forget {
        secrets::delete_kind(&id, kind);
    }
    Ok(p)
}
