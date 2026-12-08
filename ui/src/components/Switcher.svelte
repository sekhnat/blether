<script lang="ts">
  import { tick } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { fuzzyScore, kindGlyph, shortLabel } from '../lib/format';
  import Icon from './Icon.svelte';

  let query = $state('');
  let sel = $state(0);
  let input: HTMLInputElement;

  const results = $derived.by(() => {
    const scored = app.metas
      .map((m) => {
        const c = app.store.buffers[m.id]?.hotlist.counts ?? [0, 0, 0, 0];
        const activity = c[3] * 1000 + c[2] * 100 + c[1];
        const score = Math.max(fuzzyScore(query, shortLabel(m)), fuzzyScore(query, m.label), fuzzyScore(query, m.name) - 50);
        return { m, c, score: score < 0 ? -1 : score + (query ? 0 : activity), activity };
      })
      .filter((r) => r.score >= 0 && r.m.id !== (query ? -1 : app.current));
    scored.sort((a, b) => b.score - a.score || b.activity - a.activity || a.m.number - b.m.number);
    return scored.slice(0, 50);
  });

  $effect(() => {
    void query;
    sel = 0;
  });
  tick().then(() => input?.focus());

  function choose(i: number) {
    const r = results[i];
    if (r) app.select(r.m.id);
    app.switcherOpen = false;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      sel = Math.min(sel + 1, results.length - 1);
      e.preventDefault();
    } else if (e.key === 'ArrowUp') {
      sel = Math.max(sel - 1, 0);
      e.preventDefault();
    } else if (e.key === 'Enter') {
      // Without this, the Enter also reaches the composer focused after closing.
      e.preventDefault();
      choose(sel);
    } else if (e.key === 'Escape') {
      app.switcherOpen = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && (app.switcherOpen = false)}>
  <div class="dialog switcher" role="dialog" aria-label="Jump to buffer">
    {#if app.cyber}
      <div class="cy-bar"></div>
      <div class="cy-title"><span>Quick switch</span><span class="rule"></span><kbd>Esc</kbd></div>
    {/if}
    <div class="search">
      {#if app.cyber}<span class="prompt">›</span>{:else}<Icon name="search" size={17} />{/if}
      <input
        bind:this={input}
        bind:value={query}
        onkeydown={onKey}
        placeholder={app.cyber ? 'Buffer name…' : 'Jump to a channel, query or buffer…'}
      />
      {#if !app.cyber}<kbd>Esc</kbd>{/if}
    </div>
    <ul>
      {#each results as r, i (r.m.id)}
        <li>
          <button class:sel={i === sel} onclick={() => choose(i)} onmouseenter={() => (sel = i)}>
            <span class="glyph">{app.cyber ? kindGlyph(r.m.kind) : r.m.kind === 'channel' ? '#' : r.m.kind === 'private' ? '@' : '•'}</span>
            <span class="label">{shortLabel(r.m)}</span>
            <span class="where">{r.m.server ?? r.m.plugin}</span>
            {#if r.c[3]}<span class="badge hl">{r.c[3]}</span>{:else if r.c[2]}<span class="badge priv">{r.c[2]}</span
              >{:else if r.c[1]}<span class="badge">{r.c[1]}</span>{/if}
          </button>
        </li>
      {:else}
        <li class="empty">{app.cyber ? 'No match' : 'No matching buffers'}</li>
      {/each}
    </ul>
    {#if app.cyber}
      <div class="cy-hints"><span><b>↑↓</b> move</span><span><b>Enter</b> open</span><span><b>Alt+1–9</b> direct</span></div>
    {/if}
  </div>
</div>

<style>
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--border);
    color: var(--fg-faint);
  }
  .search input {
    flex: 1;
    border: 0;
    outline: none;
    background: transparent;
    font-size: 1.05em;
    color: var(--fg);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px;
    max-height: 50vh;
    overflow-y: auto;
  }
  li button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    text-align: left;
  }
  li button.sel {
    background: var(--accent-soft);
  }
  .glyph {
    width: 16px;
    text-align: center;
    color: var(--fg-faint);
  }
  .label {
    font-weight: 600;
  }
  .where {
    flex: 1;
    color: var(--fg-faint);
    font-size: 0.85em;
  }
  .badge {
    min-width: 20px;
    height: 18px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 0.72em;
    font-weight: 700;
    display: grid;
    place-items: center;
    background: var(--bg-active);
    color: var(--fg-muted);
  }
  .badge.priv {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .badge.hl {
    background: var(--danger);
    color: #fff;
  }
  .empty {
    padding: 18px;
    text-align: center;
    color: var(--fg-faint);
  }
</style>
