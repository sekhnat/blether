<script lang="ts">
  import type { Prefs, Tuning } from '../../lib/types';
  import { factor, REGIONS, SIZE_MAX, SIZE_MIN } from '../../lib/sizes';
  import { accentOf, look, tuningOf } from '../../lib/looks';
  import { ANDROID } from '../../lib/platform';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();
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
<Toggles bind:prefs list={TOGGLES.Theme} />
