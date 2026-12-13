<script lang="ts">
  import type { Prefs } from '../../lib/types';
  import { PROVIDERS } from '../../lib/embeds';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();
</script>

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
<Toggles bind:prefs list={TOGGLES.Media} />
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
