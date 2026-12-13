<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import type { Prefs } from '../../lib/types';
  import { look, LOOKS } from '../../lib/looks';
  import { ANDROID } from '../../lib/platform';
  import Toggles from './Toggles.svelte';
  import { TOGGLES, type Section } from './toggles';

  let { prefs = $bindable(), section = $bindable() }: { prefs: Prefs; section: Section } = $props();
  const current = $derived(look(prefs.theme));
  function setTheme(v: Prefs['theme']) {
    prefs.theme = v;
  }

  // Installed fonts and the custom CSS state, asked for once the Appearance section shows.
  let fonts = $state<string[]>([]);
  let cssInfo = $state<{ disabled_by_env: boolean } | null>(null);
  let cssPath = $state<string | null>(null);
  let cssError = $state<string | null>(null);
  $effect(() => {
    if (cssInfo || ANDROID) return;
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
</script>

{#if !ANDROID}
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
{#if !ANDROID && prefs.theme !== 'cyber'}
  <div class="row" data-setting="layout">
    <span>Message layout</span>
    <div class="seg">
      <button class:on={prefs.layout === 'cozy'} onclick={() => (prefs.layout = 'cozy')}>Cozy</button>
      <button class:on={prefs.layout === 'compact'} onclick={() => (prefs.layout = 'compact')}>Classic IRC</button>
    </div>
  </div>
{/if}
<div class="row" data-setting="motion">
  <span>Animations<small>System: as your {ANDROID ? 'phone' : 'desktop'} asks (reduced motion turns them off).</small></span>
  <div class="seg">
    {#each [['system', 'System'], ['reduce', 'Off'], ['full', 'On']] as [v, label] (v)}
      <button class:on={prefs.motion === v} data-value={v} onclick={() => (prefs.motion = v)}>{label}</button>
    {/each}
  </div>
</div>
<div class="row" data-setting="theme_more">
  {#if ANDROID}
    <span>Accent, sizes, layout and bar<small>Blether's Cyber look.</small></span>
  {:else}
    <span>{current.accents.length || current.id === 'cyber' ? 'Accent, sizes' : 'Text size'}, layout, bar and window frame<small>Each theme keeps its own.</small></span>
  {/if}
  <button class="btn" onclick={() => (section = 'Theme')}>{current.name} settings</button>
</div>
{#if !ANDROID}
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
<Toggles bind:prefs list={TOGGLES.Appearance} />
{#if !ANDROID}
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
