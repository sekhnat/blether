<script lang="ts">
  import { platformText } from '../lib/platform';
  // Catching up (spec ergonomics-and-history G16): every line that mentioned the user, from the
  // mention history and the loaded buffers, and the private messages of the last day, grouped
  // by buffer with the newest last. A click opens the buffer at that line.
  import { tick } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { layout } from '../lib/layout.svelte';
  import { formatTime, mentionGroups, uniqueKeys, type MentionItem } from '../lib/format';
  import Icon from './Icon.svelte';

  // The Mentions list, or the Saved one (lines saved from a message's menu).
  const saved = $derived(app.mentionsTab === 'saved');
  const items = $derived(saved ? app.savedItems : app.mentions);
  const groups = $derived(mentionGroups(items));
  const count = $derived(items.length);
  const h24 = $derived(app.prefs.time_format_24h);
  let list: HTMLDivElement;

  // Newest last: start at the bottom, and again on the other tab.
  $effect(() => {
    void app.mentionsTab;
    tick().then(() => list && (list.scrollTop = list.scrollHeight));
  });
  /** A row's key: a line can have no date (0) or an id another has, with the same text. */
  const rowKey = (it: MentionItem) => `${it.date}:${it.lineId}:${it.text}`;

  function when(ms: number): string {
    const d = new Date(ms);
    const today = new Date();
    const time = formatTime(ms, h24);
    return d.toDateString() === today.toDateString() ? time : `${d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })} ${time}`;
  }

  function open(it: MentionItem) {
    if (it.bufferId !== null) app.openAt(it.bufferId, { lineId: it.lineId, date: it.date, text: it.text });
  }

  function clear() {
    app.ask = {
      title: 'Delete the mention history?',
      message: platformText('Mentions kept on this computer (mentions.jsonl) are deleted. What the open buffers still hold stays listed here.'),
      confirmLabel: 'Delete',
      danger: true,
      onConfirm: () => app.clearMentionHistory().catch(() => {}),
    };
  }
  // Ties the tabs to the list they show.
  const uid = $props.id();
</script>

<section class="mentions-view" data-mentions-view>
  <header class:narrow={!layout.sidebarInline}>
    {#if !layout.sidebarInline}
      <button
        class="icon-btn buffers"
        class:on={layout.sidebarOpen}
        onclick={() => (layout.sidebarOpen = !layout.sidebarOpen)}
        title="Buffers"
        aria-label="Buffers"
        aria-expanded={layout.sidebarOpen}
        data-open-sidebar
      >
        <Icon name="menu" size={18} />
      </button>
    {/if}
    <Icon name={saved ? 'bookmark' : 'at'} size={18} />
    <h1 class="sr-only">{saved ? 'Saved messages' : 'Mentions'}</h1>
    <div class="tabs" role="tablist" aria-label="Lists">
      <button role="tab" id="{uid}-mentions" aria-controls="{uid}-panel" aria-selected={!saved} class:on={!saved} data-mentions-tab="mentions" onclick={() => app.openMentions('mentions')}
        ><span class="tab-name">Mentions</span></button
      >
      <button role="tab" id="{uid}-saved" aria-controls="{uid}-panel" aria-selected={saved} class:on={saved} data-mentions-tab="saved" onclick={() => app.openMentions('saved')}
        ><span class="tab-name">Saved</span></button
      >
    </div>
    <span class="sub">
      {count} · {saved
        ? platformText('kept on this computer until unsaved')
        : app.prefs.mentions_history
          ? platformText(`kept on this computer for ${app.prefs.mentions_history_days ? `${app.prefs.mentions_history_days} days` : 'ever'}`)
          : 'this session only'}
    </span>
    <span class="fill"></span>
    {#if app.prefs.mentions_history && !saved}
      <button class="btn" onclick={clear} data-mentions-clear disabled={!app.mentionHistory.length}>Clear history</button>
    {/if}
  </header>
  <div class="list" bind:this={list} role="tabpanel" id="{uid}-panel" aria-labelledby="{uid}-{saved ? 'saved' : 'mentions'}">
    {#each groups as g (`${g.profile ?? ''}\u0000${g.buffer}`)}
      {@const keys = uniqueKeys(g.items, rowKey)}
      <section class="group" data-mention-group={g.buffer}>
        <h2>
          {g.label}{#if g.server}<span>&nbsp;· {g.server}</span>{/if}{#if app.several && g.profile}<span data-mention-connection
              >&nbsp;· {app.profileById(g.profile)?.name ?? ''}</span
            >{/if}<span>&nbsp;· {g.items.length}</span>
        </h2>
        {#each g.items as it, i (keys[i])}
          <button class="item" class:private={it.private} disabled={it.bufferId === null} onclick={() => open(it)} data-mention
            title={it.bufferId === null ? 'This buffer is not open in WeeChat' : `Open ${g.label} at this message`}>
            <span class="when">{when(it.date)}</span>
            <span class="nick">{it.nick ?? ''}</span>
            <span class="text">{it.text}</span>
          </button>
        {/each}
      </section>
    {:else}
      <p class="empty">
        {#if saved}
          {platformText('Nothing saved yet. Right-click a message and choose Save to keep it here.')}
        {:else}
          No mentions {app.prefs.mentions_history ? 'kept yet' : 'in this session'}. Lines that mention your nick, and private messages of
          the last day, are listed here.
        {/if}
      </p>
    {/each}
  </div>
</section>

<style>
  .mentions-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
  }
  .buffers {
    flex: none;
    margin-left: -6px;
  }
  /* A phone: what is listed and how long it is kept goes on a line of its own, under the
     tabs, rather than squeezed into a column between them and Clear history. */
  header.narrow {
    flex-wrap: wrap;
    row-gap: 2px;
    padding: 10px 12px;
  }
  /* The filler breaks the line after the tabs; the summary and Clear history share the next. */
  header.narrow .fill {
    flex-basis: 100%;
    height: 0;
  }
  header.narrow .sub {
    order: 1;
    flex: 1;
    min-width: 0;
  }
  header.narrow .btn {
    order: 2;
  }
  header .btn {
    white-space: nowrap;
  }
  .tab-name {
    margin: 0;
    font-size: 1.15em;
    font-weight: 700;
    color: inherit;
  }
  .tabs {
    display: flex;
    gap: 4px;
  }
  .tabs button {
    padding: 2px 8px;
    border-radius: 7px;
    color: var(--fg-faint);
  }
  .tabs button:hover {
    color: var(--fg-muted);
  }
  .tabs button.on {
    color: var(--fg);
    background: var(--bg-elev-2);
  }
  .sub {
    color: var(--fg-faint);
    font-size: 0.88em;
  }
  .fill {
    flex: 1;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px 12px 18px;
  }
  h2 {
    margin: 14px 6px 6px;
    font-size: 0.82em;
    font-weight: 650;
    letter-spacing: 0.02em;
    color: var(--fg);
  }
  h2 span {
    color: var(--fg-faint);
    font-weight: 500;
  }
  .item {
    width: 100%;
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    gap: 10px;
    align-items: baseline;
    text-align: left;
    padding: 6px 8px;
    border-radius: 8px;
    box-shadow: inset 3px 0 0 var(--highlight-bar);
    background: var(--highlight-bg);
    margin-bottom: 4px;
  }
  .item.private {
    box-shadow: inset 3px 0 0 var(--accent);
    background: var(--accent-soft);
  }
  .item:not(:disabled):hover {
    filter: brightness(1.08);
  }
  .item:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .when {
    color: var(--fg-faint);
    font-size: 0.82em;
    white-space: nowrap;
  }
  .nick {
    font-weight: 650;
  }
  .text {
    overflow-wrap: anywhere;
  }
  .empty {
    color: var(--fg-faint);
    text-align: center;
    padding: 40px 20px;
  }
</style>
