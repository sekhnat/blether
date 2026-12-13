<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { open } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/app.svelte';
  import type { Prefs } from '../../lib/types';
  import { ANDROID, platformText } from '../../lib/platform';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();
  let soundError = $state<string | null>(null);
  let mentionsDeleted = $state(false);
  async function deleteMentions() {
    await app.clearMentionHistory();
    mentionsDeleted = true;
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
</script>

<Toggles bind:prefs list={TOGGLES.Notifications} />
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
