<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { open } from '@tauri-apps/plugin-dialog';
  import { chooseOpenPath, chooseSavePath } from '../lib/dialogs';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { app } from '../lib/app.svelte';
  import { factor, REGIONS, SIZE_MAX, SIZE_MIN } from '../lib/sizes';
  import { accentOf, look, LOOKS, tuningOf } from '../lib/looks';
  import { PROVIDERS } from '../lib/embeds';
  import type { Autostart, ConnectionInfo, ImportProfile, Prefs, Tuning } from '../lib/types';
  import { statusText } from '../lib/status';
  import { ANDROID, ANDROID_ONLY_PREFS, DESKTOP_ONLY_PREFS, DESKTOP_ONLY_SECTIONS, platformText } from '../lib/platform';
  import Icon from './Icon.svelte';

  type BoolKey = { [K in keyof Prefs]-?: Prefs[K] extends boolean ? K : never }[keyof Prefs];
  /** `needs`: a switch that does nothing unless another one is on (shown off and disabled). */
  type Toggle = { key: BoolKey; label: string; help?: string; needs?: BoolKey };

  const SECTIONS = ['Appearance', 'Theme', 'Sidebar', 'Messages', 'Media', 'Notifications', 'Uploads', 'Connection', 'Keyboard', 'About'] as const;
  type Section = (typeof SECTIONS)[number];
  let prefs = $state<Prefs>({ ...app.prefs });

  /** Self-update (src-tauri/src/updates.rs): how Blether was installed, and what it follows. */
  type UpdateStatus = {
    supported: boolean;
    kind: 'appimage' | 'script' | 'package' | 'dev';
    location: string | null;
    version: string;
    channel: 'releases' | 'main';
    installed: string | null;
  };
  let update = $state<UpdateStatus | null>(null);
  let checking = $state(false);
  let checkResult = $state<{ text: string; error?: boolean } | null>(null);
  if (!ANDROID)
    invoke<UpdateStatus>('update_status')
      .then((s) => (update = s))
      .catch(() => {});
  // Android: no self-update; the channel's newest APK is offered for download (mobile.rs).
  type AndroidUpdate = { version: string; channel: 'releases' | 'main'; newer: string | null; url: string | null };
  let androidUpdate = $state<AndroidUpdate | null>(null);
  if (ANDROID)
    invoke<AndroidUpdate>('android_update', { check: false })
      .then((u) => (androidUpdate = u))
      .catch(() => {});
  async function checkAndroid() {
    checking = true;
    checkResult = null;
    try {
      androidUpdate = await invoke<AndroidUpdate>('android_update', { check: true });
      if (!androidUpdate.newer) checkResult = { text: 'Up to date.' };
    } catch (e) {
      checkResult = { text: String(e), error: true };
    } finally {
      checking = false;
    }
  }
  const channel = $derived(
    prefs.update_channel === 'main' || prefs.update_channel === 'releases' ? prefs.update_channel : (update?.channel ?? androidUpdate?.channel ?? 'releases'),
  );
  const installedHow = $derived(
    !update
      ? ''
      : update.kind === 'appimage'
        ? `AppImage: ${update.location}`
        : update.kind === 'script'
          ? `Installed in ${update.location} by the install script`
          : update.kind === 'package'
            ? 'Installed with your package manager'
            : 'A development build',
  );
  async function checkNow() {
    checking = true;
    checkResult = null;
    try {
      const v = await invoke<string | null>('update_check');
      checkResult = { text: v ? `Blether ${v} is installed: restart to use it.` : 'Up to date.' };
    } catch (e) {
      checkResult = { text: String(e), error: true };
    } finally {
      checking = false;
    }
  }
  const sections = SECTIONS.filter((s) => !ANDROID || !DESKTOP_ONLY_SECTIONS.has(s));
  // The Theme section is named after the current theme ("River settings" in Appearance opens it).
  const current = $derived(look(prefs.theme));
  const tuned = $derived(tuningOf(prefs));
  const TEXTURES: Record<string, string> = {
    cyber: 'Scanlines: a faint CRT line pattern over the window.',
    console: 'Fine amber CRT lines and a soft vignette.',
    constellation: 'A sparse field of faint stars.',
    river: 'A faint paper grain.',
    threads: 'Laid-paper lines, very faint.',
    riso: 'Risograph grain and halftone dots.',
    abyss: 'A deep vignette with a soft glow.',
    concrete: 'Aggregate speckle.',
    ember: 'Warm film grain and a vignette.',
  };
  const sectionName = (s: Section) => (s === 'Theme' ? current.name : s);

  const ALL_TOGGLES: Partial<Record<Section, Toggle[]>> = {
    Appearance: [
      { key: 'monospace', label: 'Monospace messages' },
      { key: 'time_format_24h', label: '24-hour clock' },
    ],
    Sidebar: [
      { key: 'swipe_drawer', label: 'Swipe right to open the buffer list', help: 'Anywhere on the messages; a swipe left closes it. A swipe from the very edge stays Android\'s Back gesture.' },
      { key: 'sidebar_unread_only', label: 'Only show buffers with unread messages', help: 'The current buffer and pinned buffers stay visible.' },
      { key: 'sidebar_unread_button', label: 'Show the unread filter button', help: 'A button at the top of the sidebar that turns the option above on and off.' },
      { key: 'sidebar_unread_includes_low', label: 'Count joins and parts as unread' },
      { key: 'pinned_section', label: 'Show pinned buffers in their own section', help: 'Pin a buffer from its right-click menu or the pin button above the messages.' },
      {
        key: 'respect_weechat_pinned',
        label: "Respect WeeChat's pinned buffer variable",
        help: 'Buffers with the local variable "pinned" set to true (as Glowing Bear pins them) count as pinned.',
      },
      { key: 'sidebar_group_by_server', label: 'Group buffers by server', help: 'When off, buffers are listed in WeeChat buffer-number order.' },
      { key: 'sidebar_filter_field', label: 'Filter field in sidebar', help: 'Replaces the "Jump to…" button. Enter opens the top match, Esc clears it.' },
      { key: 'mark_all_read_menu', label: 'Show "Mark all as read"', help: 'In the ⋯ menu at the top of the sidebar.' },
      { key: 'mark_all_read_confirm', label: 'Ask before marking all as read' },
      {
        key: 'show_hidden_buffers',
        label: 'Show hidden buffers',
        help: 'Buffers hidden in WeeChat (/buffer hide) are listed in a Hidden section at the bottom. Hide and Unhide are in the buffer menu.',
      },
    ],
    Messages: [
      { key: 'show_join_part', label: 'Show joins, parts and quits' },
      {
        key: 'hide_filtered_lines',
        label: 'Hide lines filtered by WeeChat',
        help: 'Lines your WeeChat filters (/filter) hide. When off, they show dimmed. Filters changed with /filter here apply at once; for ones changed elsewhere, use "Reapply WeeChat filters" in the quick switcher.',
      },
      {
        key: 'nick_click_query',
        label: 'Clicking a member opens a private chat',
        help: 'When off, a click mentions them in the composer and a double-click opens the chat. Mention is also in the right-click menu.',
      },
      {
        key: 'show_buffer_keys',
        label: 'Show the keys of WeeChat tool buffers',
        help: 'Buffers such as /fset and /script have their own keys; they show as buttons under the header, and a click does what the key does in WeeChat.',
      },
      {
        key: 'keep_drafts',
        label: 'Keep unsent text and sent lines after a restart',
        help: 'Saved per buffer in drafts.json in Blether\'s data folder (~/.local/share/blether), readable only by you. Turning this off stops saving; the file stays until deleted below.',
      },
      {
        key: 'show_weechat_input',
        label: "Show WeeChat's input line",
        help: "When you also use WeeChat in a terminal: what is typed there shows under the message box, and a click copies it here. Blether never changes WeeChat's input.",
      },
      { key: 'show_nicklist', label: 'Show member list' },
      { key: 'link_channels', label: 'Link channel names', help: 'In IRC buffers, #channel opens the channel, joining it if needed.' },
      { key: 'colour_swatches', label: 'Show colour swatches', help: 'A small square after colour values such as #ff8800 or rgb(0, 128, 255).' },
      {
        key: 'math',
        label: 'Render maths',
        help: 'Formulas between $$ … $$ (display) or \\( … \\) (inline), rendered with KaTeX. Loaded only when on.',
      },
    ],
    Notifications: [
      { key: 'notifications', label: 'Notify on highlights and private messages' },
      { key: 'sound_when_focused', label: 'Play the sound even when Blether is focused', help: 'Never for the buffer you are reading.' },
      { key: 'tray_badge', label: 'Unread badge on tray icon' },
      { key: 'title_unread_count', label: 'Unread count in window title' },
      {
        key: 'mentions_history',
        label: 'Keep a history of mentions on this computer',
        help: "Lines that mention you are kept in mentions.jsonl in Blether's data folder (~/.local/share/blether), readable only by you, for the Mentions view. Turning this off stops keeping them; the file stays until deleted below.",
      },
      {
        key: 'watch_join',
        label: 'Tell me when a watched nick joins a channel',
        help: 'Nicks are watched from their menu (right-click a nick). Joins to several channels at once make one notification.',
      },
      { key: 'watch_message', label: '… when a watched nick says something, in any channel' },
      { key: 'watch_quit', label: '… when a watched nick leaves IRC' },
    ],
    Media: [
      { key: 'media_nsfw_guard', label: 'Never show automatically in messages mentioning NSFW' },
      {
        key: 'media_iframes_auto',
        label: 'Load embedded players automatically',
        help: 'Players (YouTube, Spotify, …) run the site’s own scripts, so by default they wait for a click even in automatic mode.',
      },
    ],
    Uploads: [
      { key: 'upload_confirm', label: 'Ask before uploading' },
      { key: 'upload_strip_metadata', label: 'Remove location and camera data', help: 'From JPEG, PNG and WebP images, without re-encoding them.' },
      { key: 'upload_hide_name', label: 'Hide the file name', help: 'The upload is named "upload.png" and so on. Only people with the link could see the name anyway.' },
      { key: 'upload_auto_send', label: 'Send immediately after upload', help: 'Otherwise the link is put in the message box.' },
      { key: 'upload_history', label: 'Remember my uploads so I can delete them', help: 'Kept on this computer until they expire (12 hours).' },
    ],
    Connection: [
      {
        key: 'close_to_tray',
        label: 'Keep running in the system tray when the window is closed',
        help: 'You stay connected and get notifications. Click the tray icon to bring the window back; right-click it to quit.',
      },
      {
        key: 'background_connection',
        label: 'Stay connected in the background',
        help: 'Blether keeps the connection to WeeChat open while it is not on screen, so highlights and private messages notify you; Android shows a notification meanwhile. Off: Android pauses Blether soon after you leave it, so nothing notifies until you come back; it disconnects after five minutes, and catches up when you return.',
      },
      {
        key: 'connect_on_boot',
        label: 'Connect when the phone starts',
        help: 'To the last connection, in the background, as "Stay connected in the background" keeps it (which this needs). Connections that do not remember their password are not connected.',
        needs: 'background_connection',
      },
      {
        key: 'highlights_in_service',
        label: 'Show highlights in the connection notification',
        help: 'The dark "Stay connected" notification also lists the latest highlights and private messages (expand it; tap one to open its buffer), until you open Blether. Their own notifications still show as before. Android lets only this notification have a dark background.',
        needs: 'background_connection',
      },
      { key: 'connect_on_launch', label: 'Connect on launch', help: 'Connections that do not remember their password ask for it instead.' },
      { key: 'restore_last_buffer', label: 'Reopen last buffer' },
      {
        key: 'sync_read_state',
        label: 'Sync read state with WeeChat',
        help: "Reading a buffer here also clears it in WeeChat's hotlist and moves its read marker, as seen in the terminal and other clients. When off, Blether keeps its own unread counts.",
      },
    ],
  };

  // On Android: without the switches that do nothing there, and with help worded for touch.
  const TOGGLES: Partial<Record<Section, Toggle[]>> = Object.fromEntries(
    Object.entries(ALL_TOGGLES).map(([sec, list]) => [
      sec,
      list.filter((t) => (ANDROID ? !DESKTOP_ONLY_PREFS.has(t.key) : !ANDROID_ONLY_PREFS.has(t.key))).map((t) => ({ ...t, label: platformText(t.label), help: t.help && platformText(t.help) })),
    ]),
  );

  let section = $state<Section>((SECTIONS as readonly string[]).includes(app.settingsSection ?? '') ? (app.settingsSection as Section) : 'Appearance');
  app.settingsSection = null;
  $effect(() => {
    if (!sections.includes(section)) section = 'Appearance';
  });

  // The current theme's tuning (lib/looks.ts `tuningOf`): a change keeps only what differs from
  // the theme's defaults, so a theme left alone has no entry.
  function tune(patch: Tuning) {
    const t: Tuning = { ...(prefs.theme_tuning[prefs.theme] ?? {}), ...patch };
    for (const k of Object.keys(t) as (keyof Tuning)[]) {
      const v = t[k];
      if (v == null || (k === 'frameless' && !v) || (k === 'text' && !Object.keys(v as object).length)) delete t[k];
    }
    const all = { ...prefs.theme_tuning };
    if (Object.keys(t).length) all[prefs.theme] = t;
    else delete all[prefs.theme];
    prefs.theme_tuning = all;
  }

  // Sizes (lib/sizes.ts): factors by `region` or `region.part`, 100% stored as absent.
  const pct = (v: number) => `${Math.round(v * 100)}%`;
  function setSize(key: string, v: number) {
    const t = { ...tuned.text };
    v = Math.round(v * 100) / 100;
    if (v === 1) delete t[key];
    else t[key] = v;
    tune({ text: t });
  }
  // Regions and parts this theme draws (no top bar while it is off, no prompt without one…).
  const regions = $derived(
    REGIONS.filter((r) => r.key !== 'topbar' || tuned.bar).map((r) => ({
      ...r,
      parts: r.parts.filter((p) => {
        const key = `${r.key}.${p.key}`;
        if (key === 'header.kind') return current.kindLine;
        if (key === 'composer.prompt') return !!current.prompt;
        if (key === 'composer.hints') return !!current.hints;
        if (key === 'switcher.hints') return current.switcherChrome;
        return true;
      }),
    })),
  );
  const rowPad = $derived(tuned.row_pad ?? (prefs.layout === 'compact' && !current.ircGrid ? 2 : 6));
  /** A panel width at 100% of its region: the setting, the theme's default, or the width the
   *  theme's style sheet gives it now. */
  function widthOf(key: 'sidebar_w' | 'nicklist_w' | 'nick_col', selector: string, region: string, fallback: number): number {
    const v = tuned[key];
    if (v != null) return v;
    const el = document.querySelector(selector);
    const k = (prefs.font_scale || 1) * factor(tuned.text, region);
    return el ? Math.round(el.getBoundingClientRect().width / k) : fallback;
  }
  function setTheme(v: Prefs['theme']) {
    prefs.theme = v;
  }

  // Installed fonts and the custom CSS state, asked for once the Appearance section shows.
  let fonts = $state<string[]>([]);
  let cssInfo = $state<{ disabled_by_env: boolean } | null>(null);
  let cssPath = $state<string | null>(null);
  let cssError = $state<string | null>(null);
  $effect(() => {
    if (section !== 'Appearance' || cssInfo || ANDROID) return;
    invoke<string[]>('list_fonts').then((f) => (fonts = f)).catch(() => {});
    invoke<{ disabled_by_env: boolean }>('custom_css').then((r) => (cssInfo = r)).catch(() => {});
  });

  async function editCss() {
    cssError = null;
    try {
      cssPath = await invoke<string>('edit_custom_css');
    } catch (e) {
      cssError = String(e);
    }
  }
  let soundError = $state<string | null>(null);

  // The relay's versions and scripts, while connected and the Connection section shows.
  let info = $state<ConnectionInfo | null>(null);
  let infoError = $state<string | null>(null);
  $effect(() => {
    if (section !== 'Connection' || app.status.state !== 'connected') return;
    void app.status.profile_id;
    infoError = null;
    app
      .connectionInfo()
      .then((i) => (info = i))
      .catch((e) => (infoError = String(e)));
  });
  const README = 'https://github.com/sekhnat/blether#readme';

  // Start at login (G25): the desktop's autostart entry, read each time the Connection section
  // shows (the desktop's own settings can remove it), not a preference.
  let autostart = $state<Autostart | null>(null);
  let autostartError = $state<string | null>(null);
  $effect(() => {
    if (section !== 'Connection' || ANDROID) return;
    invoke<Autostart>('autostart_status')
      .then((a) => (autostart = a))
      .catch((e) => (autostartError = String(e)));
  });
  async function setAutostart(enabled: boolean, tray: boolean) {
    autostartError = null;
    try {
      autostart = await invoke<Autostart>('set_autostart', { enabled, tray });
    } catch (e) {
      autostartError = String(e);
      autostart = await invoke<Autostart>('autostart_status').catch(() => autostart);
    }
  }

  let draftsDeleted = $state(false);
  let mentionsDeleted = $state(false);
  async function deleteMentions() {
    await app.clearMentionHistory();
    mentionsDeleted = true;
  }

  let historyDeleted = $state(false);
  function askDeleteHistory(profileId: string) {
    app.ask = {
      title: 'Delete the history of this connection?',
      message: platformText('Every message kept on this computer for this connection is deleted. What WeeChat holds stays.'),
      confirmLabel: 'Delete history',
      danger: true,
      onConfirm: () => {
        app
          .deleteHistory(profileId)
          .then(() => (historyDeleted = true))
          .catch(() => {});
      },
    };
  }

  async function deleteDrafts() {
    await app.deleteSavedDrafts();
    draftsDeleted = true;
  }

  const RISEUP = 'https://share.riseup.net/';
  const RISEUP_KEY = '59Mnk5nY6eCn4bi9GvfOXhMH54E7Bh6EMJXtyJfs';

  // Export and import of settings (G22).
  let transferNote = $state<string | null>(null);
  let importing = $state<{ path: string; profiles: ImportProfile[]; replace: Record<string, boolean>; prefs: boolean } | null>(null);
  async function exportSettings() {
    transferNote = null;
    const path = await chooseSavePath('Export settings', 'blether-settings.json', [{ name: 'Settings', extensions: ['json'] }]);
    if (!path) return;
    try {
      await app.exportSettings(path);
      // Android's picker gives a content:// URI, which says nothing to the reader.
      transferNote = ANDROID ? 'Exported. Passwords are not in the file.' : `Exported to ${path}. Passwords are not in the file.`;
    } catch (e) {
      transferNote = String(e);
    }
  }
  async function chooseImport() {
    transferNote = null;
    const path = await chooseOpenPath('Import settings', [{ name: 'Settings', extensions: ['json'] }]);
    if (!path) return;
    try {
      const profiles = await app.importPreview(path);
      importing = { path, profiles, replace: {}, prefs: false };
    } catch (e) {
      transferNote = String(e);
    }
  }
  async function runImport() {
    if (!importing) return;
    const { path, profiles, replace, prefs: withPrefs } = importing;
    try {
      await app.importSettings(
        path,
        profiles.filter((p) => p.exists && replace[p.id]).map((p) => p.id),
        withPrefs,
      );
      // The preferences shown follow the imported ones (else the next save would undo them).
      prefs = { ...app.prefs };
      const added = profiles.filter((p) => !p.exists).length;
      transferNote = `Imported: ${added} ${added === 1 ? 'connection' : 'connections'} added.`;
    } catch (e) {
      transferNote = String(e);
    }
    importing = null;
  }

  async function chooseSound() {
    const file = await open({
      title: 'Notification sound',
      multiple: false,
      directory: false,
      filters: [{ name: 'Sounds', extensions: ['oga', 'ogg', 'wav', 'flac', 'mp3', 'opus'] }],
    });
    if (typeof file === 'string') prefs.sound_file = file;
  }

  async function playSound() {
    soundError = null;
    try {
      await invoke('test_sound', { mode: prefs.sound, file: prefs.sound_file });
    } catch (e) {
      soundError = String(e);
    }
  }

  $effect(() => {
    const snapshot = $state.snapshot(prefs);
    if (JSON.stringify(snapshot) !== JSON.stringify(app.prefs)) app.savePrefs(snapshot);
  });
</script>

{#snippet sizeRow(key: string, label: string, part: boolean)}
  <div class="row size" class:part data-size-key={key}>
    <span>{label}</span>
    <input
      type="range"
      min={SIZE_MIN}
      max={SIZE_MAX}
      step="0.05"
      value={factor(tuned.text, key)}
      oninput={(e) => setSize(key, +e.currentTarget.value)}
      aria-label="{label} size"
    />
    <span class="val">{pct(factor(tuned.text, key))}</span>
    <button class="reset" title="Reset to 100%" aria-label="Reset {label} size" disabled={factor(tuned.text, key) === 1} onclick={() => setSize(key, 1)}
      >↺</button
    >
  </div>
{/snippet}

{#snippet pxRow(key: 'sidebar_w' | 'nicklist_w' | 'nick_col', label: string, min: number, max: number, value: number, help = '')}
  {@const set = prefs.theme_tuning[prefs.theme]?.[key] != null}
  <div class="row size" data-setting={key}>
    <span>{label}<small>{set ? help : `Theme default. ${help}`}</small></span>
    <input type="range" {min} {max} step="2" {value} oninput={(e) => tune({ [key]: +e.currentTarget.value })} aria-label={label} />
    <span class="val">{value}px</span>
    <button class="reset" title="Back to the theme's default" aria-label="Reset {label}" disabled={!set} onclick={() => tune({ [key]: null })}>↺</button>
  </div>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && (app.settingsOpen = false)}>
  <div class="dialog settings" role="dialog" aria-label="Settings">
    <header>
      <h2>Settings</h2>
      <button class="icon-btn" onclick={() => (app.settingsOpen = false)} aria-label="Close"><Icon name="x" /></button>
    </header>
    <div class="columns">
      <nav aria-label="Settings sections">
        {#each sections as s (s)}
          <button class:on={section === s} aria-current={section === s ? 'page' : undefined} data-section-link={s} onclick={() => (section = s)}>{sectionName(s)}</button>
        {/each}
      </nav>
      <div class="body" data-section={section}>
        <h3>{sectionName(section)}</h3>
        {#if section === 'Appearance' && !ANDROID}
          <div class="looks-block" data-setting="theme">
            <span class="looks-label" id="theme-label">Theme</span>
            <div class="looks" role="radiogroup" aria-labelledby="theme-label">
              {#each LOOKS as l (l.id)}
                <button
                  class="look"
                  class:on={prefs.theme === l.id}
                  role="radio"
                  aria-checked={prefs.theme === l.id}
                  data-value={l.id}
                  onclick={() => setTheme(l.id)}
                >
                  <span
                    class="swatch"
                    class:system={l.id === 'system'}
                    style:--sw-bg={l.swatch.bg}
                    style:--sw-accent={l.swatch.accent}
                    style:--sw-fg={l.swatch.fg}
                    aria-hidden="true"><span class="sw-dot"></span><span class="sw-bar"></span></span
                  >
                  <span class="look-name">{l.name}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}
        {#if section === 'Appearance' && !ANDROID && prefs.theme !== 'cyber'}
          <div class="row" data-setting="layout">
            <span>Message layout</span>
            <div class="seg">
              <button class:on={prefs.layout === 'cozy'} onclick={() => (prefs.layout = 'cozy')}>Cozy</button>
              <button class:on={prefs.layout === 'compact'} onclick={() => (prefs.layout = 'compact')}>Classic IRC</button>
            </div>
          </div>
        {/if}
        {#if section === 'Appearance'}
          <div class="row" data-setting="theme_more">
            {#if ANDROID}
              <span>Accent, sizes, layout and bar<small>Blether's Cyber look.</small></span>
            {:else}
              <span>{current.accents.length || current.id === 'cyber' ? 'Accent, sizes' : 'Text size'}, layout, bar and window frame<small>Each theme keeps its own.</small></span>
            {/if}
            <button class="btn" onclick={() => (section = 'Theme')}>{current.name} settings</button>
          </div>
        {/if}
        {#if section === 'Appearance' && !ANDROID}
          <div class="row" data-setting="font_family">
            <span>Interface font</span>
            <input
              class="text font"
              list="installed-fonts"
              placeholder="Theme default"
              aria-label="Interface font"
              value={prefs.font_family}
              onchange={(e) => (prefs.font_family = e.currentTarget.value.trim())}
            />
          </div>
          <div class="row" data-setting="mono_font_family">
            <span>Message font<small>Used when "Monospace messages" is on.</small></span>
            <input
              class="text font"
              list="installed-fonts"
              placeholder="Theme default"
              aria-label="Message font"
              value={prefs.mono_font_family}
              onchange={(e) => (prefs.mono_font_family = e.currentTarget.value.trim())}
            />
          </div>
          <p class="preview" data-font-preview>
            <span style:font-family="var(--font-ui)">The quick brown fox jumps over the lazy dog</span>
            <span style:font-family="var(--font-mono)">0123456789 &lt;alice&gt; #weechat</span>
          </p>
          <datalist id="installed-fonts">
            {#each fonts as f (f)}<option value={f}></option>{/each}
          </datalist>
        {/if}
        {#if section === 'Theme'}
          <p class="group">Look</p>
          {#if current.id === 'cyber'}
            <div class="row" data-setting="cyber_accent">
              <span>Accent</span>
              <div class="seg">
                {#each [['acid', 'Acid'], ['ice', 'Ice'], ['blood', 'Blood']] as [v, label] (v)}
                  <button class:on={prefs.cyber_accent === v} data-value={v} onclick={() => (prefs.cyber_accent = v as Prefs['cyber_accent'])}
                    >{label}</button
                  >
                {/each}
              </div>
            </div>
          {:else if current.accents.length}
            {@const chosen = accentOf(prefs)}
            <div class="row" data-setting="accent">
              <span>Accent</span>
              <div class="accents" role="radiogroup" aria-label="Accent">
                {#each current.accents as a (a.id)}
                  <button
                    class="accent"
                    class:on={chosen === a.id}
                    role="radio"
                    aria-checked={chosen === a.id}
                    data-value={a.id}
                    title={a.label}
                    onclick={() => (prefs.theme_accents = { ...prefs.theme_accents, [current.id]: a.id })}
                    ><span class="chip" style:background={a.color}></span>{a.label}</button
                  >
                {/each}
              </div>
            </div>
          {/if}
          {#if current.defaults.texture !== null}
            <label class="row" data-setting="texture">
              <span>Texture<small>{TEXTURES[current.id] ?? 'A faint texture over the window.'}</small></span>
              <input type="checkbox" checked={tuned.texture} onchange={(e) => tune({ texture: e.currentTarget.checked === current.defaults.texture ? null : e.currentTarget.checked })} />
            </label>
          {/if}
          <label class="row" data-setting="bar">
            <span
              >Top bar<small
                >{tuned.frameless ? 'Always on with the built-in window frame: the window buttons are in it.' : 'Mentions, the connection and a clock above the window.'}</small
              ></span
            >
            <input
              type="checkbox"
              checked={tuned.bar}
              disabled={tuned.frameless}
              onchange={(e) => tune({ bar: e.currentTarget.checked === current.defaults.bar ? null : e.currentTarget.checked })}
            />
          </label>
          {#if !ANDROID}
            <div class="row" data-setting="frameless">
              <span>Window frame<small>Built in: minimize, maximize and close in the top bar, which also moves the window.</small></span>
              <div class="seg">
                <button class:on={!tuned.frameless} data-value="system" onclick={() => tune({ frameless: false })}>System</button>
                <button class:on={tuned.frameless} data-value="built-in" onclick={() => tune({ frameless: true })}>Built in</button>
              </div>
            </div>
          {/if}

          <p class="group">Text size</p>
          <div class="row size" data-setting="font_scale">
            <span>Everything<small>All themes.</small></span>
            <input type="range" min={SIZE_MIN} max={SIZE_MAX} step="0.05" bind:value={prefs.font_scale} aria-label="Text size" />
            <span class="val">{pct(prefs.font_scale)}</span>
            <button class="reset" title="Reset to 100%" aria-label="Reset text size" disabled={prefs.font_scale === 1} onclick={() => (prefs.font_scale = 1)}>↺</button>
          </div>
          {#each regions as r (r.key)}
            {@render sizeRow(r.key, r.label, false)}
            {#if r.parts.length}
              <details class="fine" data-size-region={r.key}>
                <summary>Fine-tune {r.label.toLowerCase()}</summary>
                {#each r.parts as part (part.key)}
                  {@render sizeRow(`${r.key}.${part.key}`, part.label, true)}
                {/each}
              </details>
            {/if}
          {/each}
          <div class="actions">
            <button
              class="btn"
              data-reset-sizes
              disabled={!Object.keys(tuned.text).length && prefs.font_scale === 1}
              onclick={() => {
                tune({ text: {} });
                prefs.font_scale = 1;
              }}>Reset all sizes</button
            >
          </div>

          <p class="group">Layout</p>
          {@render pxRow('sidebar_w', 'Buffer list width', 160, 520, widthOf('sidebar_w', '.sidebar', 'sidebar', 264), 'At 100% buffer list size; it grows with that size.')}
          {@render pxRow('nicklist_w', 'Member list width', 140, 480, widthOf('nicklist_w', '.nicklist', 'members', 232), 'At 100% members size; it grows with that size.')}
          {#if current.ircGrid || prefs.layout === 'compact'}
            {@render pxRow('nick_col', 'Nick column', 60, 300, tuned.nick_col ?? 124, 'At 100% nick size; it grows with the nick size, up to about a third of the row.')}
            {#if ANDROID}
              <div class="row size" data-setting="time_gap">
                <span
                  >Space after the time<small
                    >{tuned.time_gap == null ? "The theme's: the time keeps a column of its own." : 'Between the time and the nick column.'}</small
                  ></span
                >
                <input type="range" min="0" max="16" step="1" value={tuned.time_gap ?? 8} oninput={(e) => tune({ time_gap: +e.currentTarget.value })} aria-label="Space after the time" />
                <span class="val">{tuned.time_gap ?? 8}px</span>
                <button class="reset" title="Back to the theme's spacing" aria-label="Reset space after the time" disabled={tuned.time_gap == null} onclick={() => tune({ time_gap: null })}
                  >↺</button
                >
              </div>
              <label class="row" data-setting="nick_left">
                <span>Nicks beside the time<small>Short nicks start right after the time, and each message right after its nick (messages no longer line up).</small></span>
                <input type="checkbox" checked={tuned.nick_left} onchange={(e) => tune({ nick_left: e.currentTarget.checked || null })} />
              </label>
              <div class="row size" data-setting="nick_gap">
                <span
                  >Space before the message<small>{tuned.nick_gap == null ? "The theme's." : tuned.nick_left ? 'Between the nick and the message.' : 'Between the nick column and the message.'}</small></span
                >
                <input type="range" min="0" max="24" step="1" value={tuned.nick_gap ?? 8} oninput={(e) => tune({ nick_gap: +e.currentTarget.value })} aria-label="Space before the message" />
                <span class="val">{tuned.nick_gap ?? 8}px</span>
                <button class="reset" title="Back to the theme's spacing" aria-label="Reset space before the message" disabled={tuned.nick_gap == null} onclick={() => tune({ nick_gap: null })}
                  >↺</button
                >
              </div>
            {/if}
          {/if}
          <div class="row size" data-setting="row_pad">
            <span
              >Row spacing<small
                >{tuned.row_pad == null ? `From the theme and message layout (${prefs.layout === 'compact' ? 'Classic IRC' : 'Cozy'}).` : 'Space above and below each message.'}</small
              ></span
            >
            <input type="range" min="0" max="20" step="1" value={rowPad} oninput={(e) => tune({ row_pad: +e.currentTarget.value })} aria-label="Row spacing" />
            <span class="val">{rowPad}px</span>
            <button class="reset" title="Back to the theme's spacing" aria-label="Reset row spacing" disabled={tuned.row_pad == null} onclick={() => tune({ row_pad: null })}
              >↺</button
            >
          </div>
        {/if}
        {#if section === 'Media'}
          <div class="row" data-setting="media_previews">
            <span
              >Media previews<small
                >Images, audio, video and players for links in messages. Nothing is fetched before a preview is shown. Each buffer can override
                this (the image button above its messages).</small
              ></span
            >
            <div class="seg">
              {#each [['off', 'Off'], ['click', 'Click to show'], ['auto', 'Automatic']] as [v, label] (v)}
                <button class:on={prefs.media_previews === v} data-value={v} onclick={() => (prefs.media_previews = v as Prefs['media_previews'])}
                  >{label}</button
                >
              {/each}
            </div>
          </div>
        {/if}
        {#if section === 'Uploads'}
          <div class="row" data-setting="upload_target">
            <span
              >Upload pasted and dropped files<small
                >{platformText('Encrypted on this computer, then stored for at most 12 hours. Anyone with the link can open it.')}</small
              ></span
            >
            <div class="seg">
              <button class:on={prefs.upload_target === 'off'} data-value="off" onclick={() => (prefs.upload_target = 'off')}>Off</button>
              <button class:on={prefs.upload_target === 'up1'} data-value="up1" onclick={() => (prefs.upload_target = 'up1')}
                >{prefs.upload_up1_server === RISEUP ? 'share.riseup.net' : 'Up1 server'}</button
              >
            </div>
          </div>
        {/if}
        {#if section === 'Connection' && app.status.state !== 'idle'}
          <section class="conn-info" data-connection-info>
            <h4>This connection</h4>
            <dl>
              <dt>Connection</dt>
              <dd data-info="profile">{app.profile?.name ?? '—'}</dd>
              <dt>State</dt>
              <dd data-info="state" title={app.status.message ?? undefined}>{statusText(app.status, { connected: 'Connected' })}</dd>
              {#if app.status.state === 'connected'}
                <dt>WeeChat</dt>
                <dd data-info="weechat">{info?.weechat_version ?? app.status.weechat_version ?? '—'}</dd>
                <dt>Relay API</dt>
                <dd data-info="relay">{info?.relay_api_version ?? '—'}</dd>
                <dt>Round trip</dt>
                <dd data-info="latency">{app.latency !== null ? `${app.latency} ms` : '—'}</dd>
              {/if}
            </dl>
            {#if app.status.state === 'reconnecting'}
              <div class="row">
                <span><small>{app.status.message ?? 'Blether tries again by itself.'}</small></span>
                <button class="btn" data-reconnect-now onclick={() => app.retryNow()}>Reconnect now</button>
              </div>
            {/if}
            {#if app.status.state === 'connected'}
              {#if infoError}
                <p class="note error">{infoError}</p>
              {:else if info}
                <details class="scripts" data-scripts>
                  <summary>{info.scripts.length} {info.scripts.length === 1 ? 'script' : 'scripts'} loaded in WeeChat</summary>
                  <ul>
                    {#each info.scripts as sc (sc.name)}
                      <li><b>{sc.name}</b> {sc.version}{#if sc.description}<small>{sc.description}</small>{/if}</li>
                    {/each}
                  </ul>
                </details>
              {/if}
              {#if app.profile?.target.type === 'managed'}
                <div class="row" data-irc-setup-open>
                  <span>IRC networks<small>Add a network to this computer's WeeChat, or change one, without typing /server commands.</small></span>
                  <button class="btn" onclick={() => app.openIrcSetup()}>Set up an IRC network…</button>
                </div>
              {/if}
            {/if}
            {#if app.profile}
              {@const p = app.profile}
              <label class="row" data-setting="history">
                <span
                  >{platformText('Keep a history of messages on this computer')}<small
                    >For this connection: every message seen is kept in history.db, to read while WeeChat is not reachable, to scroll and
                    search further back than WeeChat keeps, and to fill the gap after a time away.</small
                  ></span
                >
                <input type="checkbox" checked={!!p.history} onchange={(e) => app.setHistory(p.id, e.currentTarget.checked).catch(() => {})} />
              </label>
              <div class="row" data-setting="history_days">
                <span>Keep history for<small>For every connection. 0 = as long as the file exists.</small></span>
                <input
                  class="text num"
                  type="number"
                  min="0"
                  max="36500"
                  aria-label="Days messages are kept"
                  value={prefs.history_days}
                  onchange={(e) => {
                    const n = Math.round(Number(e.currentTarget.value));
                    prefs.history_days = Number.isFinite(n) ? Math.max(0, Math.min(36500, n)) : 90;
                  }}
                />
                <span class="val">days</span>
              </div>
              <div class="row" data-delete-history>
                <span>History<small>{historyDeleted ? 'Deleted.' : 'Remove the messages kept for this connection. Turning the history off keeps them.'}</small></span>
                <button class="btn" onclick={() => askDeleteHistory(p.id)}>Delete history</button>
              </div>
            {/if}
          </section>
        {/if}
        {#if section === 'Connection' && autostart}
          {@const a = autostart}
          <label class="row" data-setting="autostart">
            <span
              >Start Blether when I log in<small
                >{autostartError ?? "Adds Blether to your desktop's autostart (~/.config/autostart), where your system settings can remove it too."}</small
              ></span
            >
            <input type="checkbox" checked={a.enabled} onchange={(e) => setAutostart(e.currentTarget.checked, a.tray)} />
          </label>
          {#if a.enabled}
            <label class="row" data-setting="autostart_tray">
              <span
                >Start in the tray<small
                  >Starts hidden, connecting and notifying as usual; click the tray icon to open the window. Without a tray the window opens.</small
                ></span
              >
              <input type="checkbox" checked={a.tray} onchange={(e) => setAutostart(true, e.currentTarget.checked)} />
            </label>
          {/if}
        {/if}
        {#each TOGGLES[section] ?? [] as t (t.key)}
          {@const off = !!t.needs && !prefs[t.needs]}
          <label class="row" class:disabled={off} data-setting={t.key}>
            <span>{t.label}{#if t.help}<small>{t.help}</small>{/if}</span>
            {#if off}
              <input type="checkbox" checked={false} disabled />
            {:else}
              <input type="checkbox" bind:checked={prefs[t.key]} />
            {/if}
          </label>
        {/each}
        {#if section === 'Connection'}
          <div class="row" data-settings-transfer>
            <span
              >Settings file<small
                >{transferNote ??
                  'Connections, pinned buffers, per-buffer settings, watched nicks and preferences, to keep or to move to another computer. Passwords are never in it.'}</small
              ></span
            >
            <span class="buttons">
              <button class="btn" onclick={exportSettings} data-export-settings>Export…</button>
              <button class="btn" onclick={chooseImport} data-import-settings>Import…</button>
            </span>
          </div>
          {#if importing}
            {@const imp = importing}
            <section class="import" data-import>
              {#each imp.profiles as p (p.id)}
                <label class="row" data-import-profile={p.name}>
                  <span
                    >{p.name}<small>{p.exists ? 'Already here: tick to replace it with the one in the file.' : 'New: added.'}</small></span
                  >
                  {#if p.exists}
                    <input type="checkbox" bind:checked={imp.replace[p.id]} />
                  {/if}
                </label>
              {/each}
              <label class="row" data-import-prefs>
                <span>Replace my preferences<small>Appearance, notifications, messages and the rest, with those in the file.</small></span>
                <input type="checkbox" bind:checked={imp.prefs} />
              </label>
              <div class="row">
                <span></span>
                <span class="buttons">
                  <button class="btn" onclick={() => (importing = null)}>Cancel</button>
                  <button class="btn primary" onclick={runImport} data-import-run>Import</button>
                </span>
              </div>
            </section>
          {/if}
        {/if}
        {#if section === 'Appearance' && !ANDROID}
          <label class="row" data-setting="custom_css">
            <span
              >Use custom CSS<small
                >Your own style sheet, custom.css in Blether's config folder, applied on every save. If it ever hides these settings, start
                Blether with BLETHER_NO_CUSTOM_CSS=1 or --no-custom-css.</small
              ></span
            >
            <input type="checkbox" bind:checked={prefs.custom_css} disabled={cssInfo?.disabled_by_env} />
          </label>
          {#if cssInfo?.disabled_by_env}
            <p class="note" data-css-disabled>Custom CSS is ignored for this run (BLETHER_NO_CUSTOM_CSS or --no-custom-css).</p>
          {:else if prefs.custom_css}
            <div class="row">
              <span>{#if cssError}<small class="error">{cssError}</small>{:else if cssPath}<small>{cssPath}</small>{/if}</span>
              <button class="btn" onclick={editCss}>Edit…</button>
            </div>
          {/if}
        {/if}
        {#if section === 'Messages'}
          <div class="row" data-setting="paste_confirm_lines">
            <span
              >Ask before sending more than<small
                >Pasted or typed text with more lines is sent as one message per line on IRC; above this many, Blether asks first. 0 = never ask.</small
              ></span
            >
            <input
              class="text num"
              type="number"
              min="0"
              max="1000"
              aria-label="Lines before asking"
              value={prefs.paste_confirm_lines}
              onchange={(e) => {
                const n = Math.round(Number(e.currentTarget.value));
                prefs.paste_confirm_lines = Number.isFinite(n) ? Math.max(0, Math.min(1000, n)) : 5;
              }}
            />
            <span class="val">lines</span>
          </div>
          <div class="row" data-delete-drafts>
            <span>Saved drafts<small>{draftsDeleted ? 'Deleted.' : 'Remove drafts.json now. What is typed in this session stays.'}</small></span>
            <button class="btn" onclick={deleteDrafts}>Delete saved drafts</button>
          </div>
        {/if}
        {#if section === 'Media'}
          <div class="row" data-setting="media_max_mb">
            <span>Largest preview to download</span>
            <input
              class="text num"
              type="number"
              min="1"
              max="200"
              aria-label="Largest preview in MB"
              value={prefs.media_max_mb}
              onchange={(e) => (prefs.media_max_mb = Math.max(1, Math.min(200, Math.round(Number(e.currentTarget.value) || 10))))}
            />
            <span class="val">MB</span>
          </div>
          <h3>Sources</h3>
          {#each PROVIDERS as p (p.id)}
            <label class="row" data-setting="provider-{p.id}">
              <span>{p.label}{#if p.frame}<small>Player from {p.label}</small>{/if}</span>
              <input
                type="checkbox"
                checked={prefs.media_providers[p.id] !== false}
                onchange={(e) => (prefs.media_providers = { ...prefs.media_providers, [p.id]: e.currentTarget.checked })}
              />
            </label>
          {/each}
        {/if}
        {#if section === 'Uploads'}
          <div class="row" data-setting="paste_upload_lines">
            <span
              >Offer to upload pastes longer than<small
                >Pasted text with more lines, or over 10 KB, can be uploaded and sent as a link instead. 0 = never offer.</small
              ></span
            >
            <input
              class="text num"
              type="number"
              min="0"
              max="10000"
              aria-label="Lines before offering an upload"
              value={prefs.paste_upload_lines}
              onchange={(e) => {
                const n = Math.round(Number(e.currentTarget.value));
                prefs.paste_upload_lines = Number.isFinite(n) ? Math.max(0, Math.min(10000, n)) : 15;
              }}
            />
            <span class="val">lines</span>
          </div>
          <details class="advanced">
            <summary>Advanced: another Up1 server</summary>
            <div class="row" data-setting="upload_up1_server">
              <span>Server</span>
              <input
                class="text"
                type="url"
                aria-label="Up1 server"
                value={prefs.upload_up1_server}
                onchange={(e) => (prefs.upload_up1_server = e.currentTarget.value.trim() || RISEUP)}
              />
            </div>
            <div class="row" data-setting="upload_up1_api_key">
              <span>API key</span>
              <input
                class="text"
                type="text"
                aria-label="Up1 API key"
                value={prefs.upload_up1_api_key}
                onchange={(e) => (prefs.upload_up1_api_key = e.currentTarget.value.trim())}
              />
            </div>
            {#if prefs.upload_up1_server !== RISEUP}
              <div class="row">
                <span></span>
                <button
                  class="btn"
                  onclick={() => {
                    prefs.upload_up1_server = RISEUP;
                    prefs.upload_up1_api_key = RISEUP_KEY;
                  }}>Use share.riseup.net</button
                >
              </div>
            {/if}
          </details>
          {#if prefs.upload_history}
            <div class="row">
              <span>Shares<small>Uploads of the last 12 hours, with their links and delete links. Also in the ⋯ menu above the buffer list and in the quick switcher.</small></span>
              <button class="btn" onclick={() => app.openShares()} data-show-shares>Show shares…</button>
            </div>
          {/if}
        {/if}
        {#if section === 'Notifications'}
          {#if !ANDROID}
            <div class="row" data-setting="sound">
              <span
                >Play a sound<small
                  >For highlights and private messages, also with notifications off. When the desktop can play it with the notification, it does,
                  so do-not-disturb applies.</small
                ></span
              >
              <div class="seg">
                {#each [['off', 'Off'], ['theme', 'Sound theme'], ['file', 'Custom file']] as [v, label] (v)}
                  <button class:on={prefs.sound === v} data-value={v} onclick={() => (prefs.sound = v as Prefs['sound'])}>{label}</button>
                {/each}
              </div>
            </div>
            {#if prefs.sound === 'file'}
              <div class="row" data-setting="sound_file">
                <input
                  class="text"
                  type="text"
                  placeholder="/path/to/sound.oga"
                  aria-label="Sound file"
                  value={prefs.sound_file ?? ''}
                  onchange={(e) => (prefs.sound_file = e.currentTarget.value.trim() || null)}
                />
                <button class="btn" onclick={chooseSound}>Choose…</button>
              </div>
            {/if}
            {#if prefs.sound !== 'off'}
              <div class="row">
                <span>{#if soundError}<small class="error">{soundError}</small>{/if}</span>
                <button class="btn" data-play-sound onclick={playSound} disabled={prefs.sound === 'file' && !prefs.sound_file}>Play</button>
              </div>
            {/if}
          {/if}
          <div class="row" data-setting="mentions_history_days">
            <span>Keep mentions for<small>0 = as long as the file exists.</small></span>
            <input
              class="text num"
              type="number"
              min="0"
              max="3650"
              aria-label="Days mentions are kept"
              value={prefs.mentions_history_days}
              onchange={(e) => {
                const n = Math.round(Number(e.currentTarget.value));
                prefs.mentions_history_days = Number.isFinite(n) ? Math.max(0, Math.min(3650, n)) : 30;
              }}
            />
            <span class="val">days</span>
          </div>
          <div class="row" data-watch-list>
            <span
              >Watched nicks<small
                >{app.watchList.length ? 'For this connection. At most one notification per nick a minute.' : platformText('None yet: right-click a nick and choose Watch.')}</small
              ></span
            >
            <span class="watch-list">
              {#each app.watchList as nick (nick)}
                <button class="btn chip" title="Stop watching {nick}" onclick={() => app.setWatched(nick, false).catch(() => {})} data-unwatch={nick}
                  >{nick} ×</button
                >
              {/each}
            </span>
          </div>
          <div class="row" data-delete-mentions>
            <span>Mention history<small>{mentionsDeleted ? 'Deleted.' : 'Remove the mentions kept for this connection.'}</small></span>
            <button class="btn" onclick={deleteMentions} disabled={!app.status.profile_id}>Delete mention history</button>
          </div>
        {/if}
        {#if section === 'About' && ANDROID}
          <div class="row" data-about-version>
            <span>Blether {androidUpdate?.version ?? ''}<small>The Android app, from GitHub.</small></span>
            <button class="btn" data-about-readme onclick={() => openUrl(README).catch(() => {})}>Read me</button>
          </div>
          <div class="row" data-setting="update_channel">
            <span>Updates from<small>Releases: tested versions. Main: a build of every change as it lands; newer, less tested.</small></span>
            <div class="seg">
              <button class:on={channel === 'releases'} data-value="releases" onclick={() => (prefs.update_channel = 'releases')}>Releases</button>
              <button class:on={channel === 'main'} data-value="main" onclick={() => (prefs.update_channel = 'main')}>Main</button>
            </div>
          </div>
          <div class="row">
            <span
              >{#if androidUpdate?.newer}<small data-update-result>Blether {androidUpdate.newer} is out: download and open it to install.</small
                >{:else if checkResult}<small class:error={checkResult.error} data-update-result>{checkResult.text}</small>{/if}</span
            >
            {#if androidUpdate?.url}
              <button class="btn primary" data-update-download onclick={() => openUrl(androidUpdate!.url!).catch(() => {})}>Download</button>
            {:else}
              <button class="btn" data-update-check disabled={checking} onclick={checkAndroid}>{checking ? 'Checking…' : 'Check now'}</button>
            {/if}
          </div>
        {/if}
        {#if section === 'About' && !ANDROID}
          <div class="row" data-about-version>
            <span>Blether {update?.version ?? ''}<small>{installedHow}</small></span>
            <button class="btn" data-about-readme onclick={() => openUrl(README).catch(() => {})}>Read me</button>
          </div>
          {#if update?.supported}
            <label class="row" data-setting="update_automatically">
              <span
                >Update automatically<small
                  >New versions are downloaded from GitHub, checked against Blether's signing key and installed. They take effect when
                  Blether restarts.</small
                ></span
              >
              <input type="checkbox" bind:checked={prefs.update_automatically} />
            </label>
            <div class="row" data-setting="update_channel">
              <span>Updates from<small>Releases: tested versions. Main: a build of every change as it lands; newer, less tested.</small></span>
              <div class="seg">
                <button class:on={channel === 'releases'} data-value="releases" onclick={() => (prefs.update_channel = 'releases')}>Releases</button>
                <button class:on={channel === 'main'} data-value="main" onclick={() => (prefs.update_channel = 'main')}>Main</button>
              </div>
            </div>
            <div class="row">
              <span
                >{#if checkResult}<small class:error={checkResult.error} data-update-result>{checkResult.text}</small>{:else if update.installed}<small
                    data-update-result>Blether {update.installed} is installed: restart to use it.</small
                  >{/if}</span
              >
              <button class="btn" data-update-check disabled={checking} onclick={checkNow}>{checking ? 'Checking…' : 'Check now'}</button>
            </div>
          {:else if update}
            <p class="note" data-update-unsupported>
              {update.kind === 'package' ? 'Installed with your package manager: update Blether there.' : 'A development build: it does not update itself.'}
            </p>
          {/if}
        {/if}
        {#if section === 'Keyboard'}
          <dl class="keys">
            <dt><kbd>Ctrl</kbd> <kbd>K</kbd></dt><dd>Jump to a buffer or person, or find a /command</dd>
            <dt><kbd>Alt</kbd> <kbd>A</kbd></dt><dd>Next buffer with activity</dd>
            <dt><kbd>Alt</kbd> <kbd>↑</kbd> <kbd>↓</kbd></dt><dd>Previous / next buffer</dd>
            <dt><kbd>Alt</kbd> <kbd>1</kbd>…<kbd>9</kbd></dt><dd>Buffer by position</dd>
            <dt><kbd>Tab</kbd></dt><dd>Complete nick or command (WeeChat completion)</dd>
            <dt><kbd>Shift</kbd> <kbd>Enter</kbd></dt><dd>New line</dd>
            <dt><kbd>Ctrl</kbd> <kbd>,</kbd></dt><dd>Settings</dd>
          </dl>
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 14px 6px 20px;
  }
  h2 {
    margin: 0;
    font-size: 1.15em;
  }
  .settings {
    width: min(760px, calc(100vw - 32px));
  }
  .columns {
    display: grid;
    grid-template-columns: 170px 1fr;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 8px 16px 12px;
  }
  nav button {
    text-align: left;
    padding: 7px 10px;
    border-radius: 7px;
    color: var(--fg-muted);
  }
  nav button:hover {
    background: var(--bg-hover);
  }
  nav button.on {
    background: var(--bg-elev-2);
    color: var(--fg);
    font-weight: 600;
  }
  .body {
    padding: 0 20px 20px;
    /* A steady height across sections, within the dialog's own limit (header ~56px). */
    height: max(200px, min(70vh, 88vh - 72px));
    overflow-y: auto;
    border-left: 1px solid var(--border);
  }
  @media (max-width: 560px) {
    .columns {
      grid-template-columns: 1fr;
    }
    nav {
      flex-direction: row;
      flex-wrap: wrap;
    }
    .body {
      border-left: none;
      /* The whole dialog scrolls instead (no scroll area inside a scroll area). */
      height: auto;
      overflow: visible;
    }
    .looks {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  h3 {
    margin: 14px 0 6px;
    font-size: 0.74em;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-faint);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
    border-bottom: 1px solid var(--border);
  }
  .row > span:first-child {
    flex: 1;
    padding: 8px 0;
  }
  .row small {
    display: block;
    margin-top: 2px;
    color: var(--fg-faint);
    font-size: 0.85em;
    line-height: 1.35;
  }
  .group {
    margin: 18px 0 2px;
    font-size: 0.78em;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
  .row.size input[type='range'] {
    flex: 0 1 220px;
    min-width: 90px;
  }
  .row.size.part {
    padding-left: 16px;
  }
  .reset {
    width: 26px;
    height: 26px;
    flex: none;
    color: var(--fg-muted);
  }
  .reset:disabled {
    visibility: hidden;
  }
  .row.size .val {
    width: 52px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    padding: 10px 0 2px;
  }
  .fine {
    border-bottom: 1px solid var(--border);
  }
  .fine summary {
    padding: 6px 0 6px 16px;
    cursor: pointer;
    font-size: 0.86em;
    color: var(--fg-faint);
  }
  .fine summary:hover {
    color: var(--fg);
  }
  .fine[open] summary {
    border-bottom: 1px solid var(--border);
  }
  .fine .row:last-child {
    border-bottom: 0;
  }
  .val {
    width: 44px;
    text-align: right;
    color: var(--fg-muted);
    font-variant-numeric: tabular-nums;
  }
  input[type='checkbox'] {
    width: 18px;
    height: 18px;
    accent-color: var(--accent);
  }
  input[type='range'] {
    accent-color: var(--accent);
  }
  /* Theme cards (lib/looks.ts), as in the Appearance mockup: a swatch and the name. */
  .looks-block {
    padding: 10px 0 12px;
    border-bottom: 1px solid var(--border);
  }
  .looks-label {
    display: block;
    padding-bottom: 10px;
  }
  .looks {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }
  .look {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 10px;
    text-align: left;
    color: var(--fg);
  }
  .look:hover {
    border-color: var(--border-strong);
    background: var(--bg-hover);
  }
  .look.on {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .swatch {
    height: 34px;
    border-radius: 7px;
    display: flex;
    align-items: flex-end;
    gap: 4px;
    padding: 5px;
    box-sizing: border-box;
    background: var(--sw-bg);
    box-shadow: inset 0 0 0 1px rgba(127, 127, 127, 0.25);
  }
  .swatch.system {
    background: linear-gradient(135deg, #ffffff 50%, #14151b 50%);
  }
  .sw-dot {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--sw-accent);
    flex: none;
  }
  .sw-bar {
    flex: 1;
    height: 5px;
    border-radius: 3px;
    background: var(--sw-fg);
    opacity: 0.75;
  }
  .look-name {
    font-size: 0.86em;
    font-weight: 650;
    padding: 0 2px;
  }
  .accents {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 6px 0;
  }
  .accent {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 10px 0 6px;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: 0.88em;
    color: var(--fg-muted);
  }
  .accent:hover {
    border-color: var(--border-strong);
    color: var(--fg);
  }
  .accent.on {
    border-color: var(--accent);
    color: var(--fg);
    font-weight: 650;
  }
  .chip {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px rgba(127, 127, 127, 0.3);
  }
  .seg {
    display: inline-flex;
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 2px;
  }
  .seg button {
    padding: 4px 12px;
    border-radius: 6px;
    font-size: 0.9em;
    color: var(--fg-muted);
  }
  .seg button.on {
    background: var(--bg);
    color: var(--fg);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.15);
  }
  input.text {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--fg);
    font: inherit;
  }
  input.text.num {
    flex: 0 0 80px;
  }
  input.text.font {
    flex: 0 1 260px;
  }
  .preview {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 8px 0 4px;
    padding: 8px 10px;
    border-radius: 7px;
    background: var(--bg-elev-2);
    color: var(--fg-muted);
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex-shrink: 0;
  }
  .import {
    margin: 0 0 14px;
    padding: 4px 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  .conn-info {
    margin: 0 0 14px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  .conn-info h4 {
    margin: 0 0 8px;
    font-size: 0.85em;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--fg-faint);
  }
  .conn-info dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 14px;
    margin: 0;
  }
  .conn-info dt {
    color: var(--fg-muted);
  }
  .conn-info dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .scripts {
    margin-top: 8px;
  }
  .scripts summary {
    cursor: pointer;
    color: var(--fg-muted);
  }
  .scripts ul {
    margin: 6px 0 0;
    padding-left: 18px;
  }
  .scripts small {
    display: block;
    color: var(--fg-faint);
  }
  .note {
    margin: 8px 0;
    color: var(--warn);
    font-size: 0.9em;
  }
  .advanced {
    margin: 10px 0 4px;
    color: var(--fg-muted);
  }
  .advanced summary {
    cursor: pointer;
    padding: 6px 0;
  }
  .error {
    color: var(--danger) !important;
  }
  .keys {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 16px;
    margin: 8px 0 0;
    font-size: 0.92em;
  }
  dd {
    margin: 0;
    color: var(--fg-muted);
  }
  .watch-list {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
  }
  .btn.chip {
    padding: 2px 10px;
    font-size: 0.88em;
  }
</style>
