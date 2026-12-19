//! Commands about settings: connections, preferences, drafts, pins, mentions, the watch list, history, and export and import.

use crate::*;
use crate::commands::blocking;

/// The mention history of a profile, oldest first (empty while it is not kept).
#[tauri::command]
pub(crate) async fn mentions(app: State<'_, App>, profile_id: String) -> Result<Vec<core::Mention>, String> {
    let (on, days) = {
        let p = &app.settings.lock().prefs;
        (p.mentions_history, p.mentions_history_days)
    };
    if !on {
        return Ok(Vec::new());
    }
    let log = app.shell.mentions.clone();
    tauri::async_runtime::spawn_blocking(move || log.load(&profile_id, days, now_ms()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Delete a profile's mention history.
#[tauri::command]
pub(crate) async fn clear_mentions(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    let log = app.shell.mentions.clone();
    tauri::async_runtime::spawn_blocking(move || log.clear(&profile_id)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Keep, or stop keeping, a profile's history on this computer (G19). Turning it off keeps
/// what is stored; [`delete_history`] deletes it.
#[tauri::command]
pub(crate) async fn set_history(handle: AppHandle, profile_id: String, on: bool) -> Result<Profile, String> {
    // Opening the history (SQLite) may take a while, as saving the settings.
    blocking(&handle, move |app| {
        let (profile, days) = {
            let mut settings = app.settings.lock();
            let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("no such profile")?;
            p.history = on;
            let profile = p.clone();
            settings.save().map_err(|e| e.to_string())?;
            (profile, settings.prefs.history_days)
        };
        if let Some(core) = app.conns.get(&profile_id) {
            core.set_history(history_for(&app.history, &profile, days));
        }
        Ok(profile)
    })
    .await?
}

/// Delete everything the history holds for a profile.
#[tauri::command]
pub(crate) async fn delete_history(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    let days = app.settings.lock().prefs.history_days;
    let Some(store) = app.history.existing(days) else { return Ok(()) };
    tauri::async_runtime::spawn_blocking(move || store.delete_profile(&profile_id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Write the profiles, pins, overrides, watched nicks and preferences to a file (G22),
/// never a secret.
#[tauri::command]
pub(crate) async fn export_settings(handle: AppHandle, app: State<'_, App>, path: String) -> Result<(), String> {
    let file = settings_io::exported(&app.settings.lock());
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    write_chosen(&handle, &path, bytes).await
}

/// The profiles of a settings file, and which exist here, before importing it.
#[tauri::command]
pub(crate) async fn import_preview(handle: AppHandle, app: State<'_, App>, path: String) -> Result<Vec<settings_io::ImportProfile>, String> {
    let file = settings_io::parse(&read_chosen(&handle, &path).await?)?;
    Ok(settings_io::preview(&app.settings.lock(), &file))
}

/// Import a settings file (G22): new profiles are added, those in `replace` replaced, the
/// others kept; one with SSH options that run commands only if its id is in `accept_risky`.
/// The preferences are replaced when `prefs`. Returns the settings now in use.
#[tauri::command]
pub(crate) async fn import_settings(
    handle: AppHandle,
    app: State<'_, App>,
    path: String,
    replace: Vec<String>,
    accept_risky: Option<Vec<String>>,
    prefs: bool,
) -> Result<Settings, String> {
    let file = settings_io::parse(&read_chosen(&handle, &path).await?)?;
    let (old_prefs, new_prefs) = {
        let mut settings = app.settings.lock();
        let old = settings_io::merge(&mut settings, file, &replace, &accept_risky.unwrap_or_default(), prefs);
        app.conns.set_watch(settings.watch.clone());
        app.conns.set_notify_overrides(settings.notify_overrides.clone());
        (old, settings.prefs.clone())
    };
    app.save_settings().await?;
    if prefs {
        // As if chosen in Settings: the tray, sounds, CSS and the rest follow, and what was
        // kept goes if the file keeps less (the settings hold the new preferences already).
        apply_prefs(handle, app.clone(), &old_prefs, new_prefs)?;
    }
    Ok(app.settings.lock().clone())
}

/// The built-in WeeChat was set up from Blether, or the offer skipped: don't offer it again.
#[tauri::command]
pub(crate) async fn set_onboarded(handle: AppHandle, profile_id: String) -> Result<Profile, String> {
    blocking(&handle, move |app| {
        let mut settings = app.settings.lock();
        let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("no such profile")?;
        p.onboarded = true;
        let profile = p.clone();
        settings.save().map_err(|e| e.to_string())?;
        Ok(profile)
    })
    .await?
}

/// The watched nicks of a profile (G17).
#[tauri::command]
pub(crate) async fn set_watch(handle: AppHandle, profile_id: String, nicks: Vec<String>) -> Result<(), String> {
    blocking(&handle, move |app| {
        let all = {
            let mut settings = app.settings.lock();
            let mut nicks: Vec<String> = nicks.into_iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
            nicks.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            if nicks.is_empty() {
                settings.watch.remove(&profile_id);
            } else {
                settings.watch.insert(profile_id, nicks);
            }
            settings.save().map_err(|e| e.to_string())?;
            settings.watch.clone()
        };
        app.conns.set_watch(all);
        Ok(())
    })
    .await?
}

/// The Mentions view was opened: what came before is seen.
#[tauri::command]
pub(crate) async fn set_mentions_seen(handle: AppHandle, profile_id: String, date: i64) -> Result<(), String> {
    blocking(&handle, move |app| {
        let mut settings = app.settings.lock();
        settings.mentions_seen.insert(profile_id, date);
        settings.save().map_err(|e| e.to_string())
    })
    .await?
}

/// Notifications muted, always on, or as the global setting (`None`) in one buffer.
#[tauri::command]
pub(crate) async fn set_notify_override(handle: AppHandle, profile_id: String, buffer: String, value: Option<NotifyOverride>) -> Result<(), String> {
    blocking(&handle, move |app| {
        let all = {
            let mut settings = app.settings.lock();
            let map = settings.notify_overrides.entry(profile_id.clone()).or_default();
            match value {
                Some(v) => {
                    map.insert(buffer, v);
                }
                None => {
                    map.remove(&buffer);
                }
            }
            if map.is_empty() {
                settings.notify_overrides.remove(&profile_id);
            }
            settings.save().map_err(|e| e.to_string())?;
            settings.notify_overrides.clone()
        };
        app.conns.set_notify_overrides(all);
        Ok(())
    })
    .await?
}

/// Start or stop watching `custom.css` to match the preference. The UI gets its contents as
/// the `custom-css` event on every change.
pub(crate) fn sync_css_watcher(handle: &AppHandle, slot: &Mutex<Option<custom_css::Watcher>>, on: bool) {
    let mut w = slot.lock();
    if !on || custom_css::disabled_by_env() {
        *w = None;
    } else if w.is_none() {
        let h = handle.clone();
        match custom_css::Watcher::start(custom_css::path(), move |css| {
            let _ = h.emit("custom-css", css);
        }) {
            Ok(watcher) => *w = Some(watcher),
            Err(e) => tracing::warn!("cannot watch {}: {e}", custom_css::path().display()),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ProfileInput {
    id: Option<String>,
    name: String,
    target: Target,
    #[serde(default = "yes")]
    remember_password: bool,
}

pub(crate) fn yes() -> bool {
    true
}

/// Keyring calls (D-Bus) can wait for the user to unlock the wallet: this runs on a blocking
/// thread, and never holds the settings lock while it does.
#[tauri::command]
pub(crate) async fn save_profile(
    handle: AppHandle,
    profile: ProfileInput,
    password: Option<String>,
    totp_secret: Option<String>,
    forget_ssh_secret: Option<bool>,
) -> Result<Profile, String> {
    blocking(&handle, move |app| save_profile_now(app, profile, password, totp_secret, forget_ssh_secret)).await?
}

fn save_profile_now(app: &App, profile: ProfileInput, password: Option<String>, totp_secret: Option<String>, forget_ssh_secret: Option<bool>) -> Result<Profile, String> {
    let (id, existing) = {
        let settings = app.settings.lock();
        let id = profile.id.unwrap_or_else(|| settings::random_token(9));
        let existing = settings.profile(&id).cloned();
        (id, existing)
    };
    let mut p = Profile {
        id: id.clone(),
        name: profile.name.trim().to_owned(),
        target: profile.target,
        has_totp_secret: existing.as_ref().is_some_and(|e| e.has_totp_secret),
        remember_password: profile.remember_password,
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
    // Keep a pinned certificate when the URL did not change.
    if let (Some(Profile { target: Target::Remote { url: old_url, pinned_cert: Some(pin), .. }, .. }), Target::Remote { url, pinned_cert, .. }) =
        (&existing, &mut p.target)
        && old_url == url
        && pinned_cert.is_none()
    {
        *pinned_cert = Some(pin.clone());
    }
    if !remembers_password(&p) {
        // Never written; any password stored earlier is removed.
        secrets::delete_kind(&id, Kind::Password);
    } else if let Some(pw) = password.filter(|p| !p.is_empty()) {
        secrets::set(&id, Kind::Password, &pw)?;
    }
    match totp_secret.as_deref().map(str::trim) {
        Some("") => {
            secrets::delete_kind(&id, Kind::TotpSecret);
            p.has_totp_secret = false;
        }
        Some(secret) => {
            weechat_api::auth::totp_code(secret, 0).map_err(|e| e.to_string())?;
            secrets::set(&id, Kind::TotpSecret, secret)?;
            p.has_totp_secret = true;
        }
        None => {}
    }
    #[cfg(mobile)]
    mobile::keep_ssh_key(&id, &p.target)?;
    if p.has_ssh_secret && (forget_ssh_secret == Some(true) || !matches!(p.target, Target::Ssh { .. })) {
        secrets::delete_kind(&id, Kind::SshPassword);
        secrets::delete_kind(&id, Kind::SshPassphrase);
        p.has_ssh_secret = false;
    }
    let mut settings = app.settings.lock();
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
    settings.upsert(p.clone());
    settings.save().map_err(|e| e.to_string())?;
    Ok(p)
}

/// Where a password or secret saved now would go: the keyring, or `secrets.json` when no
/// keyring can be reached (asked on a blocking thread: over D-Bus it may wait for an unlock).
#[tauri::command]
pub(crate) async fn secret_storage() -> secrets::Backend {
    tauri::async_runtime::spawn_blocking(secrets::probe).await.unwrap_or(secrets::Backend::File)
}

/// Forget the `/secure` passphrase saved for a profile (WeeChat asks for it again).
#[tauri::command]
pub(crate) async fn forget_secure_passphrase(handle: AppHandle, id: String) -> Result<Profile, String> {
    blocking(&handle, move |app| {
        secrets::delete_kind(&id, Kind::WeechatPassphrase);
        let mut settings = app.settings.lock();
        let p = settings.profiles.iter_mut().find(|p| p.id == id).ok_or("unknown profile")?;
        p.has_secure_passphrase = false;
        let p = p.clone();
        settings.save().map_err(|e| e.to_string())?;
        Ok(p)
    })
    .await?
}

#[tauri::command]
pub(crate) async fn delete_profile(handle: AppHandle, app: State<'_, App>, id: String) -> Result<(), String> {
    // Its connection closes first, if open.
    disconnect_profile(&app, &id).await;
    let key = id.clone();
    blocking(&handle, move |app| {
        {
            let mut settings = app.settings.lock();
            settings.profiles.retain(|p| p.id != key);
            settings.save().map_err(|e| e.to_string())?;
        }
        secrets::delete(&key);
        Ok::<_, String>(())
    })
    .await??;
    let days = app.settings.lock().prefs.history_days;
    if let Some(store) = app.history.existing(days) {
        let _ = tauri::async_runtime::spawn_blocking(move || store.delete_profile(&id)).await;
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn save_prefs(handle: AppHandle, app: State<'_, App>, prefs: Prefs) -> Result<(), String> {
    let old = app.settings.lock().prefs.clone();
    apply_prefs(handle, app, &old, prefs)
}

/// What a change of preferences does besides being kept.
#[derive(Debug, Default, PartialEq, Eq)]
struct PrefsEffects {
    /// Upload history turned off: what was kept goes.
    forget_uploads: bool,
    /// History kept for another number of days: older lines go.
    purge_history: bool,
    /// How updates are looked for changed (the desktop's updates).
    #[cfg_attr(mobile, allow(dead_code))]
    update_changed: bool,
}

impl PrefsEffects {
    fn of(old: &Prefs, new: &Prefs) -> Self {
        PrefsEffects {
            forget_uploads: old.upload_history && !new.upload_history,
            purge_history: old.history_days != new.history_days,
            update_changed: (old.update_automatically, &old.update_channel) != (new.update_automatically, &new.update_channel),
        }
    }
}

/// Use `prefs`, which replace `old` (the ones in use until now, which the settings may no
/// longer hold: an import).
fn apply_prefs(handle: AppHandle, app: State<'_, App>, old: &Prefs, mut prefs: Prefs) -> Result<(), String> {
    // A choice made in Settings, or one made earlier, means no need to ask on close.
    prefs.close_to_tray_asked |= old.close_to_tray_asked || prefs.close_to_tray != old.close_to_tray;
    // Settings save on every change (each step of a slider): only touch the tray and the
    // title when what they show changed.
    let effects = PrefsEffects::of(old, &prefs);
    let indicators = Indicators::from(&prefs);
    let indicators_changed = std::mem::replace(&mut *app.shell.indicators.lock(), indicators) != indicators;
    sync_css_watcher(&handle, &app.css_watcher, prefs.custom_css);
    // Turned off: what was kept goes (a file to remove: not on every change).
    if effects.forget_uploads {
        let h = handle.clone();
        tauri::async_runtime::spawn_blocking(move || h.state::<App>().uploads.forget_all());
    }
    app.shell.mentions_on.store(prefs.mentions_history, Ordering::Relaxed);
    if effects.purge_history {
        app.history.purge(prefs.history_days);
    }
    #[cfg(mobile)]
    mobile::prefs_changed(&prefs);
    app.conns.set_prefs(prefs.clone());
    if indicators_changed {
        app.conns.refresh_unread();
    }
    // In use at once; written once the changes stop (a slider sends one per step).
    app.settings.lock().prefs = prefs;
    app.save_soon(handle.clone(), PREFS_SAVE_DELAY);
    #[cfg(desktop)]
    if effects.update_changed {
        updates::nudge(&handle);
    }
    Ok(())
}

/// How long [`save_prefs`] waits for more changes before writing the settings.
const PREFS_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(300);

#[derive(Serialize)]
pub(crate) struct CustomCss {
    /// Ignored for this run (`BLETHER_NO_CUSTOM_CSS`, `--no-custom-css`).
    disabled_by_env: bool,
    /// The style sheet, if it exists (and is not ignored).
    css: Option<String>,
}

/// The style sheet, for the UI to apply when custom CSS is on (it asks only then; the
/// preference may not be saved yet when it does).
#[tauri::command]
pub(crate) async fn custom_css() -> Result<CustomCss, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let disabled_by_env = custom_css::disabled_by_env();
        CustomCss { disabled_by_env, css: (!disabled_by_env).then(|| custom_css::read(&custom_css::path())).flatten() }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Saved drafts and sent lines of a profile, by buffer full name (none while keeping them is
/// off).
#[tauri::command]
pub(crate) fn drafts(app: State<'_, App>, profile_id: String) -> drafts::ProfileDrafts {
    if !app.settings.lock().prefs.keep_drafts {
        return drafts::ProfileDrafts::new();
    }
    app.drafts.get(&profile_id)
}

/// Replace a profile's saved drafts and sent lines (nothing is written while keeping them is
/// off). Off the main thread: it writes the file.
#[tauri::command]
pub(crate) async fn save_drafts(app: State<'_, App>, profile_id: String, entries: drafts::ProfileDrafts) -> Result<(), String> {
    if !app.settings.lock().prefs.keep_drafts {
        return Ok(());
    }
    let d = app.drafts.clone();
    tauri::async_runtime::spawn_blocking(move || d.set(&profile_id, entries)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Delete `drafts.json` (Settings → Messages).
#[tauri::command]
pub(crate) async fn delete_drafts(app: State<'_, App>) -> Result<(), String> {
    let d = app.drafts.clone();
    tauri::async_runtime::spawn_blocking(move || d.delete()).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Replace the pinned buffers (full names) of a profile.
#[tauri::command]
pub(crate) async fn set_pins(handle: AppHandle, profile_id: String, names: Vec<String>) -> Result<(), String> {
    blocking(&handle, move |app| {
        let mut settings = app.settings.lock();
        if names.is_empty() {
            settings.pins.remove(&profile_id);
        } else {
            settings.pins.insert(profile_id, names);
        }
        settings.save().map_err(|e| e.to_string())
    })
    .await?
}

/// The saved messages of a connection, oldest first.
#[tauri::command]
pub(crate) async fn saved_lines(handle: AppHandle, profile_id: String) -> Result<Vec<core::Mention>, String> {
    blocking(&handle, move |app| app.saved.load(&profile_id).map_err(|e| e.to_string())).await?
}

#[tauri::command]
pub(crate) async fn save_line(handle: AppHandle, line: core::Mention) -> Result<(), String> {
    blocking(&handle, move |app| app.saved.save(&line).map(|_| ()).map_err(|e| e.to_string())).await?
}

#[tauri::command]
pub(crate) async fn unsave_line(handle: AppHandle, line: core::Mention) -> Result<(), String> {
    blocking(&handle, move |app| app.saved.unsave(&line).map(|_| ()).map_err(|e| e.to_string())).await?
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_change_of_preferences_does() {
        let old = Prefs { history_days: 30, upload_history: true, ..Prefs::default() };
        assert_eq!(PrefsEffects::of(&old, &old), PrefsEffects::default());
        let new = Prefs { history_days: 7, upload_history: false, update_automatically: !old.update_automatically, ..old.clone() };
        assert_eq!(PrefsEffects::of(&old, &new), PrefsEffects { forget_uploads: true, purge_history: true, update_changed: true });
    }
}
