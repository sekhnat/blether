<script lang="ts">
  import { modal } from '../lib/dialog';
  import { onDestroy, tick } from 'svelte';
  import { app } from '../lib/app.svelte';
  // Jumps to buffers and people, and puts commands in the message box (nothing runs from here).
  import { completedCommand, cpLen, kindGlyph, nickIndex, paletteEntries, shortLabel } from '../lib/format';
  import Icon from './Icon.svelte';

  // Sharing (Android's Share → Blether): only buffers and people, and the choice receives it.
  const sharing = app.share !== null;
  // Closed without a choice: the share is dropped.
  onDestroy(() => (app.share = null));

  let query = $state('');
  let sel = $state(0);
  let input: HTMLInputElement;

  // People of the loaded buffers, built only while a name is being looked for: once from the
  // second letter, not again at each one typed.
  const lookingForPeople = $derived(query.length >= 2 && !query.startsWith('/'));
  const people = $derived(lookingForPeople ? nickIndex(Object.values(app.store.buffers)) : []);

  // WeeChat's completion of a /command on the current buffer, asked for after a short pause;
  // an answer to an older query is dropped.
  let commands = $state<string[]>([]);
  let asked = 0;
  $effect(() => {
    const q = query;
    const id = ++asked;
    if (sharing || !q.startsWith('/') || app.current === null) {
      commands = [];
      return;
    }
    const t = setTimeout(async () => {
      try {
        const c = await app.complete(q, cpLen(q));
        if (id === asked) commands = c.list.slice(0, 50).map((w) => completedCommand(q, c, w));
      } catch {
        if (id === asked) commands = [];
      }
    }, 150);
    return () => clearTimeout(t);
  });

  /** Blether's own views, found by name. */
  const ACTIONS = [
    { key: 'mentions', label: 'Mentions' },
    { key: 'saved', label: 'Saved messages' },
    { key: 'search', label: 'Search messages' },
    ...(app.buffer ? [{ key: 'find', label: 'Find in this buffer' }] : []),
    { key: 'filters', label: 'Reapply WeeChat filters' },
    app.away.length ? { key: 'back', label: "I'm back (no longer away)" } : { key: 'away', label: 'Set away' },
    ...(app.uploadsOn && app.prefs.upload_history ? [{ key: 'shares', label: 'Shares (uploaded files)' }] : []),
  ];
  const runAction = (key: string) => {
    if (key === 'mentions') app.openMentions();
    else if (key === 'saved') app.openMentions('saved');
    else if (key === 'search') app.openSearch();
    else if (key === 'find') app.openFind();
    else if (key === 'filters') app.refreshFilters();
    else if (key === 'away') app.setAway();
    else if (key === 'back') app.back().catch(() => {});
    else if (key === 'shares') app.openShares();
  };

  const results = $derived(
    paletteEntries(query, {
      metas: app.prefs.show_hidden_buffers ? app.allMetas : app.metas,
      counts: (id) => app.store.buffers[id]?.hotlist.counts ?? [0, 0, 0, 0],
      current: app.current,
      people,
      commands,
      actions: sharing ? [] : ACTIONS,
    }),
  );

  $effect(() => {
    void query;
    sel = 0;
  });
  tick().then(() => input?.focus());

  function choose(i: number) {
    const r = results[i];
    if (sharing && r && (r.kind === 'buffer' || r.kind === 'person')) app.shareTo(r.kind === 'buffer' ? r.meta.id : r.person.target.id);
    app.switcherOpen = false;
    if (!r || sharing) return;
    if (r.kind === 'buffer') app.select(r.meta.id);
    else if (r.kind === 'command') app.insert(r.command, 'command');
    else if (r.kind === 'action') runAction(r.key.slice('action:'.length));
    else {
      // Their query, or a channel they are in with a mention ready.
      app.select(r.person.target.id);
      if (!r.person.query) app.insert(r.person.nick);
    }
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
  // The options' ids, for the field's aria-activedescendant.
  const uid = $props.id();
  // The option chosen with the arrows stays in view.
  $effect(() => {
    document.getElementById(`${uid}-${sel}`)?.scrollIntoView({ block: 'nearest' });
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && (app.switcherOpen = false)}>
  <div class="dialog switcher" role="dialog" use:modal aria-label={sharing ? 'Share to a buffer' : 'Jump to buffer'} data-sharing={sharing || undefined}>
    {#if app.cyber}<div class="cy-bar"></div>{/if}
    {#if app.look.switcherChrome}
      <div class="sw-title" data-switcher-title><span>{sharing ? 'Share to…' : 'Quick switch'}</span><span class="rule"></span><kbd>Esc</kbd></div>
    {/if}
    <div class="search">
      {#if app.look.prompt}<span class="prompt">{app.look.prompt}</span>{:else}<Icon name="search" size={17} />{/if}
      <input
        bind:this={input}
        bind:value={query}
        onkeydown={onKey}
        role="combobox"
        aria-label={sharing ? 'Share to a buffer or person' : 'Jump to a buffer, person or command'}
        aria-expanded="true"
        aria-controls="{uid}-list"
        aria-autocomplete="list"
        aria-activedescendant={results.length ? `${uid}-${sel}` : undefined}
        placeholder={sharing
          ? 'Share to a buffer or person…'
          : app.look.switcherChrome
            ? 'Buffer, person or /command…'
            : 'Jump to a buffer, person or /command…'}
      />
      {#if !app.look.switcherChrome}<kbd>Esc</kbd>{/if}
    </div>
    <ul role="listbox" id="{uid}-list" aria-label="Matches">
      {#each results as r, i (r.key)}
        <li role="none">
          <!-- An option of the list: chosen with the arrows in the field (aria-activedescendant), or
               clicked; not a Tab stop of its own. -->
          <button
            role="option"
            id="{uid}-{i}"
            aria-selected={i === sel}
            tabindex="-1"
            class:sel={i === sel}
            onclick={() => choose(i)}
            onmouseenter={() => (sel = i)}
            data-palette={r.kind}
          >
            {#if r.kind === 'buffer'}
              <span class="glyph">{app.cyber ? kindGlyph(r.meta.kind) : r.meta.kind === 'channel' ? '#' : r.meta.kind === 'private' ? '@' : '•'}</span>
              <span class="label">{shortLabel(r.meta)}</span>
              <span class="where"
                >{r.meta.server ?? r.meta.plugin}{#if app.several}&nbsp;· {app.profileById(app.profileOf(r.meta.id))?.name ?? ''}{/if}</span
              >
              {#if r.counts[3]}<span class="badge hl">{r.counts[3]}</span>{:else if r.counts[2]}<span class="badge priv">{r.counts[2]}</span
                >{:else if r.counts[1]}<span class="badge">{r.counts[1]}</span>{/if}
            {:else if r.kind === 'action'}
              <span class="glyph"><Icon name="at" size={14} /></span>
              <span class="label">{r.label}</span>
              <span class="where">Blether</span>
            {:else if r.kind === 'command'}
              <span class="glyph">/</span>
              <span class="label mono">{r.command}</span>
              <span class="where">to the message box</span>
            {:else}
              <span class="glyph"><Icon name="users" size={14} /></span>
              <span class="label">{r.person.nick}</span>
              <span class="where">{r.person.query ? 'query' : r.person.target.label}{r.person.target.server ? ` · ${r.person.target.server}` : ''}</span>
            {/if}
          </button>
        </li>
      {:else}
        <li class="empty" role="none">{app.look.switcherChrome ? 'No match' : query.startsWith('/') ? 'No matching command' : 'Nothing matches'}</li>
      {/each}
    </ul>
    {#if app.look.switcherChrome}
      <div class="sw-hints" data-switcher-hints><span><b>↑↓</b> move</span><span><b>Enter</b> {sharing ? 'share' : 'open'}</span>{#if !sharing}<span><b>/</b> commands</span><span><b>Alt+1–9</b> direct</span>{/if}</div>
    {/if}
  </div>
</div>

<style>
  /* Quick switch title, prompt and key hints (themes with lib/looks.ts `switcherChrome`). */
  .sw-title {
    display: flex;
    align-items: center;
    gap: calc(10px * var(--k-switcher, 1));
    padding: calc(12px * var(--k-switcher, 1)) calc(16px * var(--k-switcher, 1)) 0;
    color: var(--fg-faint);
    font-size: 0.75em;
    font-weight: 650;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .sw-title .rule {
    flex: 1;
    height: 1px;
    background: var(--border);
  }
  .prompt {
    flex: none;
    color: var(--accent);
    font-family: var(--font-mono);
    font-weight: 700;
    font-size: 1.1em;
  }
  .sw-hints {
    display: flex;
    gap: calc(16px * var(--k-switcher-hints, 1));
    padding: calc(8px * var(--k-switcher-hints, 1)) calc(16px * var(--k-switcher-hints, 1));
    border-top: 1px solid var(--border);
    color: var(--fg-faint);
    font-size: calc(0.78em * var(--f-switcher-hints, 1));
  }
  .sw-hints b {
    color: var(--fg-muted);
    font-weight: 650;
  }
  .search {
    display: flex;
    align-items: center;
    gap: calc(10px * var(--k-switcher-input, 1));
    padding: calc(12px * var(--k-switcher-input, 1)) calc(14px * var(--k-switcher-input, 1));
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
    padding: calc(6px * var(--k-switcher-results, 1));
    max-height: 50vh;
    overflow-y: auto;
  }
  li button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: calc(10px * var(--k-switcher-results, 1));
    padding: calc(8px * var(--k-switcher-results, 1)) calc(10px * var(--k-switcher-results, 1));
    border-radius: calc(8px * var(--k-switcher-results, 1));
    text-align: left;
  }
  li button.sel {
    background: var(--accent-soft);
  }
  .glyph {
    width: calc(16px * var(--k-switcher-results, 1));
    text-align: center;
    color: var(--fg-faint);
  }
  .label {
    font-weight: 600;
  }
  .label.mono {
    font-family: var(--font-mono);
  }
  .where {
    flex: 1;
    color: var(--fg-faint);
    font-size: 0.85em;
  }
  .badge {
    min-width: calc(20px * var(--k-switcher-results, 1));
    height: calc(18px * var(--k-switcher-results, 1));
    padding: 0 calc(6px * var(--k-switcher-results, 1));
    border-radius: calc(9px * var(--k-switcher-results, 1));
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
    color: var(--danger-fg, #fff);
  }
  .empty {
    padding: calc(18px * var(--k-switcher-results, 1));
    text-align: center;
    color: var(--fg-faint);
  }
</style>
