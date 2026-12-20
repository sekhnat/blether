<script lang="ts">
  import { platformText } from '../lib/platform';
  // Message search (spec ergonomics-and-history G15): every line WeeChat holds for this buffer
  // or every buffer, matched in Blether (the relay has no search). A result opens its buffer at
  // the line; Older and Newer walk the results of the buffer shown.
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { formatTime, snippetParts } from '../lib/format';
  import type { SearchHit } from '../lib/types';
  import Icon from './Icon.svelte';

  let input = $state<HTMLInputElement>();
  onMount(() => input?.focus());

  // Search again 300 ms after the form or the buffer changes.
  $effect(() => {
    void JSON.stringify(app.searchForm);
    void app.current;
    const t = setTimeout(() => app.runSearch(), 300);
    return () => clearTimeout(t);
  });

  const f = $derived(app.searchForm);
  const hits = $derived(app.searchResults?.hits ?? []);
  const here = $derived(hits.filter((h) => h.buffer_id === app.current));
  let at = $state(-1);
  $effect(() => {
    void app.searchResults;
    at = -1;
  });

  const h24 = $derived(app.prefs.time_format_24h);
  function when(ms: number): string {
    const d = new Date(ms);
    const time = formatTime(ms, h24);
    return d.toDateString() === new Date().toDateString() ? time : `${d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })} ${time}`;
  }
  /** A hit's buffer; its connection too when the search went through several. */
  const label = (id: number) => {
    const l = app.store.buffers[id]?.meta.label ?? '?';
    return app.several && f.allConnections ? `${l} · ${app.profileById(app.profileOf(id))?.name ?? ''}` : l;
  };

  function open(h: SearchHit) {
    at = here.indexOf(h);
    app.openAt(h.buffer_id, { lineId: h.line_id, date: h.date, text: '' });
  }
  /** Results are newest first: older is further down the list. */
  function step(dir: 1 | -1) {
    if (!here.length) return;
    const next = at < 0 ? (dir === 1 ? 0 : here.length - 1) : Math.min(Math.max(at + dir, 0), here.length - 1);
    open(here[next]);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      app.searchOpen = false;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      step(e.shiftKey ? -1 : 1);
    }
  }
</script>

<aside class="search" aria-label="Search messages" data-search-panel>
  <header>
    <Icon name="search" size={16} />
    <h2>Search</h2>
    <span class="fill"></span>
    <button class="icon-btn" title="Close" aria-label="Close search" onclick={() => (app.searchOpen = false)} data-search-close><Icon name="x" size={15} /></button>
  </header>
  <div class="form">
    <input
      bind:this={input}
      class="text"
      type="search"
      placeholder="Words to find…"
      aria-label="Words to find"
      bind:value={app.searchForm.text}
      onkeydown={onKey}
      data-search-input
    />
    <div class="seg" role="group" aria-label="Where">
      <button class:on={!f.all} onclick={() => (app.searchForm.all = false)} data-search-scope="buffer">This buffer</button>
      <button class:on={f.all} onclick={() => (app.searchForm.all = true)} data-search-scope="all">All buffers</button>
    </div>
    <div class="row">
      <input class="text" type="text" placeholder="From nick" aria-label="From nick" bind:value={app.searchForm.nick} onkeydown={onKey} data-search-nick />
      <input class="text" type="date" aria-label="Since" title="Since" bind:value={app.searchForm.since} data-search-since />
    </div>
    <label class="check"><input type="checkbox" bind:checked={app.searchForm.matchCase} /> Match case</label>
    <label class="check"><input type="checkbox" bind:checked={app.searchForm.mentionsOnly} data-search-mentions /> Only mentions of me</label>
    {#if app.several && f.all}
      <label class="check"
        ><input type="checkbox" bind:checked={app.searchForm.allConnections} data-search-connections /> All connections, not only {app.profile?.name ??
          'this one'}</label
      >
    {/if}
  </div>
  <div class="status" role="status" data-search-status>
    {#if app.searchError}
      <span class="error">{app.searchError}</span>
    {:else if app.searchBusy}
      Searching…
    {:else if app.searchResults}
      {hits.length}{app.searchResults.truncated ? '+' : ''} result{hits.length === 1 ? '' : 's'}{app.searchResults.truncated ? ` (the first ${hits.length})` : ''}
      {#if app.searchResults.skipped}
        <span class="skipped" data-search-skipped
          >· {app.searchResults.skipped === 1 ? 'one buffer' : `${app.searchResults.skipped} buffers`} could not be searched in full</span
        >
      {/if}
    {/if}
    <span class="fill"></span>
    <button class="icon-btn" title={platformText('Newer (Shift+Enter)')} aria-label="Newer match" disabled={!here.length} onclick={() => step(-1)} data-search-newer
      ><Icon name="chevron" size={14} stroke={2.2} /></button
    >
    <button class="icon-btn down" title={platformText('Older (Enter)')} aria-label="Older match" disabled={!here.length} onclick={() => step(1)} data-search-older
      ><Icon name="chevron" size={14} stroke={2.2} /></button
    >
  </div>
  <ul class="results">
    {#each hits as h (`${h.buffer_id}:${h.line_id}:${h.date}`)}
      <li>
        <button class="hit" class:current={here[at] === h} class:hl={h.highlight} onclick={() => open(h)} data-search-hit>
          <span class="meta">
            <span class="when">{when(h.date)}</span>
            {#if f.all}<span class="buf">{label(h.buffer_id)}</span>{/if}
            {#if h.nick}<span class="nick">{h.nick}</span>{/if}
          </span>
          <span class="snippet">{#each snippetParts(h.snippet, h.ranges) as p, i (i)}{#if p.mark}<mark>{p.text}</mark>{:else}{p.text}{/if}{/each}</span>
        </button>
      </li>
    {/each}
  </ul>
</aside>

<style>
  .search {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    border-left: 1px solid var(--border);
    background: var(--bg-elev);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 10px 6px 14px;
    color: var(--fg-muted);
  }
  h2 {
    margin: 0;
    font-size: 0.95em;
    color: var(--fg);
  }
  .fill {
    flex: 1;
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 12px 8px;
  }
  input.text {
    width: 100%;
    min-width: 0;
    height: 30px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--fg);
    font: inherit;
  }
  .row {
    display: flex;
    gap: 6px;
  }
  .seg {
    display: flex;
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 2px;
  }
  .seg button {
    flex: 1;
    padding: 4px 8px;
    border-radius: 6px;
    font-size: 0.88em;
    color: var(--fg-muted);
  }
  .seg button.on {
    background: var(--bg);
    color: var(--fg);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.15);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 0.88em;
    color: var(--fg-muted);
  }
  .status {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px 4px 14px;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    font-size: 0.85em;
    color: var(--fg-faint);
    min-height: 34px;
  }
  .status .icon-btn {
    transform: rotate(180deg);
  }
  .status .icon-btn.down {
    transform: none;
  }
  .error {
    color: var(--danger);
  }
  .results {
    list-style: none;
    margin: 0;
    padding: 6px;
    overflow-y: auto;
    flex: 1;
    min-height: 0;
  }
  .hit {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 2px;
    text-align: left;
    padding: 6px 8px;
    border-radius: 8px;
    font-size: 0.9em;
  }
  .hit:hover {
    background: var(--bg-hover);
  }
  .hit.current {
    background: var(--accent-soft);
  }
  .hit.hl {
    box-shadow: inset 3px 0 0 var(--highlight-bar);
  }
  .meta {
    display: flex;
    gap: 8px;
    font-size: 0.85em;
    color: var(--fg-faint);
  }
  .nick {
    color: var(--fg-muted);
    font-weight: 650;
  }
  .buf {
    color: var(--accent);
  }
  .snippet {
    overflow-wrap: anywhere;
    color: var(--fg);
  }
  mark {
    background: color-mix(in oklab, var(--accent) 35%, transparent);
    color: inherit;
    border-radius: 3px;
  }
</style>
