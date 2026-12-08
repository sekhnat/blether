<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { open } from '@tauri-apps/plugin-dialog';
  import { app } from '../lib/app.svelte';
  import { PROVIDERS } from '../lib/embeds';
  import type { Prefs, UploadRecord } from '../lib/types';
  import Icon from './Icon.svelte';

  type BoolKey = { [K in keyof Prefs]: Prefs[K] extends boolean ? K : never }[keyof Prefs];
  type Toggle = { key: BoolKey; label: string; help?: string };

  const SECTIONS = ['Appearance', 'Sidebar', 'Messages', 'Media', 'Notifications', 'Uploads', 'Connection', 'Keyboard'] as const;
  type Section = (typeof SECTIONS)[number];

  const TOGGLES: Partial<Record<Section, Toggle[]>> = {
    Appearance: [
      { key: 'monospace', label: 'Monospace messages' },
      { key: 'time_format_24h', label: '24-hour clock' },
    ],
    Sidebar: [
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
    ],
    Messages: [
      { key: 'show_join_part', label: 'Show joins, parts and quits' },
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
      { key: 'close_to_tray', label: 'Keep running in the system tray when the window is closed' },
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
      { key: 'connect_on_launch', label: 'Connect on launch', help: 'Connections that do not remember their password ask for it instead.' },
      { key: 'restore_last_buffer', label: 'Reopen last buffer' },
      {
        key: 'sync_read_state',
        label: 'Sync read state with WeeChat',
        help: "Reading a buffer here also clears it in WeeChat's hotlist and moves its read marker, as seen in the terminal and other clients. When off, Blether keeps its own unread counts.",
      },
    ],
  };

  let section = $state<Section>('Appearance');

  // Installed fonts and the custom CSS state, asked for once the Appearance section shows.
  let fonts = $state<string[]>([]);
  let cssInfo = $state<{ disabled_by_env: boolean } | null>(null);
  let cssPath = $state<string | null>(null);
  let cssError = $state<string | null>(null);
  $effect(() => {
    if (section !== 'Appearance' || cssInfo) return;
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

  // Recent uploads, when the Uploads section shows.
  let uploads = $state<UploadRecord[]>([]);
  let uploadError = $state<string | null>(null);
  $effect(() => {
    if (section !== 'Uploads') return;
    void prefs.upload_history;
    invoke<UploadRecord[]>('upload_history').then((u) => (uploads = u)).catch(() => {});
  });
  async function deleteUpload(ident: string) {
    uploadError = null;
    try {
      await invoke('upload_delete', { ident });
      uploads = uploads.filter((u) => u.ident !== ident);
    } catch (e) {
      uploadError = String(e);
    }
  }
  const ago = (ms: number) => {
    const min = Math.round((Date.now() - ms) / 60_000);
    return min < 1 ? 'just now' : min < 60 ? `${min} min ago` : `${Math.floor(min / 60)} h ${min % 60} min ago`;
  };
  const RISEUP = 'https://share.riseup.net/';
  const RISEUP_KEY = '59Mnk5nY6eCn4bi9GvfOXhMH54E7Bh6EMJXtyJfs';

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
  let prefs = $state<Prefs>({ ...app.prefs });

  $effect(() => {
    const snapshot = $state.snapshot(prefs);
    if (JSON.stringify(snapshot) !== JSON.stringify(app.prefs)) app.savePrefs(snapshot);
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && (app.settingsOpen = false)}>
  <div class="dialog settings" role="dialog" aria-label="Settings">
    <header>
      <h2>Settings</h2>
      <button class="icon-btn" onclick={() => (app.settingsOpen = false)} aria-label="Close"><Icon name="x" /></button>
    </header>
    <div class="columns">
      <nav aria-label="Settings sections">
        {#each SECTIONS as s (s)}
          <button class:on={section === s} aria-current={section === s ? 'page' : undefined} onclick={() => (section = s)}>{s}</button>
        {/each}
      </nav>
      <div class="body" data-section={section}>
        <h3>{section}</h3>
        {#if section === 'Appearance'}
          <div class="row" data-setting="theme">
            <span>Theme</span>
            <div class="seg">
              {#each [['system', 'System'], ['light', 'Light'], ['dark', 'Dark'], ['cyber', 'Cyber']] as [v, label] (v)}
                <button class:on={prefs.theme === v} onclick={() => (prefs.theme = v as Prefs['theme'])}>{label}</button>
              {/each}
            </div>
          </div>
          {#if prefs.theme === 'cyber'}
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
            <label class="row" data-setting="cyber_scanlines">
              <span>Scanlines<small>A faint CRT line pattern over the window.</small></span>
              <input type="checkbox" bind:checked={prefs.cyber_scanlines} />
            </label>
          {/if}
          <div class="row" data-setting="layout">
            <span>Message layout</span>
            <div class="seg">
              <button class:on={prefs.layout === 'cozy'} onclick={() => (prefs.layout = 'cozy')}>Cozy</button>
              <button class:on={prefs.layout === 'compact'} onclick={() => (prefs.layout = 'compact')}>Classic IRC</button>
            </div>
          </div>
          <div class="row" data-setting="font_scale">
            <span>Text size</span>
            <input type="range" min="0.85" max="1.3" step="0.05" bind:value={prefs.font_scale} />
            <span class="val">{Math.round(prefs.font_scale * 100)}%</span>
          </div>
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
                >Encrypted on this computer, then stored for at most 12 hours. Anyone with the link can open it.</small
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
        {#each TOGGLES[section] ?? [] as t (t.key)}
          <label class="row" data-setting={t.key}>
            <span>{t.label}{#if t.help}<small>{t.help}</small>{/if}</span>
            <input type="checkbox" bind:checked={prefs[t.key]} />
          </label>
        {/each}
        {#if section === 'Appearance'}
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
            <h3>Recent uploads</h3>
            {#each uploads as u (u.ident)}
              <div class="row upload" data-upload={u.ident}>
                <span>{u.name}<small>{ago(u.time)} · {u.link}</small></span>
                <button class="btn" data-upload-delete onclick={() => deleteUpload(u.ident)}>Delete now</button>
              </div>
            {:else}
              <p class="note muted">None in the last 12 hours.</p>
            {/each}
            {#if uploadError}<p class="note error">{uploadError}</p>{/if}
          {/if}
        {/if}
        {#if section === 'Notifications'}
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
        {#if section === 'Keyboard'}
          <dl class="keys">
            <dt><kbd>Ctrl</kbd> <kbd>K</kbd></dt><dd>Jump to buffer</dd>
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
  .row.upload small {
    word-break: break-all;
  }
  .note.muted {
    color: var(--fg-faint);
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
</style>
