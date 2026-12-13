<script lang="ts">
  import { app } from '../../lib/app.svelte';
  import type { Prefs } from '../../lib/types';
  import { platformText } from '../../lib/platform';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();
  const RISEUP = 'https://share.riseup.net/';
  const RISEUP_KEY = '59Mnk5nY6eCn4bi9GvfOXhMH54E7Bh6EMJXtyJfs';
</script>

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
<Toggles bind:prefs list={TOGGLES.Uploads} />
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
