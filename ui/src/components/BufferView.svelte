<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { plain, shortLabel } from '../lib/format';
  import type { BufferState } from '../lib/store';
  import Composer from './Composer.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import Icon from './Icon.svelte';
  import Nicklist from './Nicklist.svelte';
  import Spans from './Spans.svelte';
  import Timeline from './Timeline.svelte';

  let { buffer }: { buffer: BufferState } = $props();
  let topicOpen = $state(false);

  const m = $derived(buffer.meta);
  const showNicklist = $derived(app.prefs.show_nicklist && m.has_nicklist && buffer.nicklist.nicks.length > 0);
  const pinned = $derived(app.isPinned(m));

  // Previews here: as in settings, on, or off.
  let previewMenu = $state<{ x: number; y: number } | null>(null);
  const previewItems = $derived.by((): MenuItem[] => {
    const over = app.mediaOverride(m.name);
    const item = (id: string, label: string, value: boolean | null): MenuItem => ({
      id,
      label,
      icon: over === value ? 'check' : undefined,
      onSelect: () => app.setMediaOverride(m.name, value),
    });
    return [
      item('previews-default', `Previews here: as in settings (${app.prefs.media_previews === 'off' ? 'off' : 'on'})`, null),
      item('previews-on', 'Previews here: on', true),
      item('previews-off', 'Previews here: off', false),
    ];
  });
  const memberCount = $derived(buffer.nicklist.nicks.filter((n) => n.visible).length);

  function toggleNicklist() {
    app.savePrefs({ ...app.prefs, show_nicklist: !app.prefs.show_nicklist });
  }
</script>

<div class="view" class:with-nicklist={showNicklist}>
  <section class="main">
    <header>
      <div class="title-block">
        <h1>
          {#if m.kind === 'channel'}<span class="glyph">#</span>{shortLabel(m)}{:else}{m.label}{/if}
          {#if m.modes}<span class="modes">{m.modes}</span>{/if}
        </h1>
        {#if plain(m.title).trim()}
          <button class="topic" class:open={topicOpen} onclick={() => (topicOpen = !topicOpen)} title="Show full topic">
            <Spans spans={m.title} context={m} />
          </button>
        {/if}
      </div>
      <div class="actions">
        {#if app.status.state === 'reconnecting'}
          <span class="pill warn">Reconnecting…</span>
        {/if}
        <button
          class="icon-btn"
          class:on={previewMenu !== null}
          title="Media previews in this buffer"
          aria-haspopup="menu"
          data-previews-menu
          onclick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            previewMenu = { x: r.right - 220, y: r.bottom + 4 };
          }}
        >
          <Icon name="image" size={16} />
        </button>
        <button
          class="icon-btn"
          class:on={pinned}
          onclick={() => app.togglePin(m)}
          title={pinned ? 'Unpin' : 'Pin to the top of the sidebar'}
          aria-pressed={pinned}
          data-pin
        >
          <Icon name="pin" size={16} />
        </button>
        {#if m.has_nicklist}
          <button class="icon-btn" class:on={app.prefs.show_nicklist} onclick={toggleNicklist} title="Members">
            <Icon name="users" size={17} />
            {#if memberCount}<span class="count">{memberCount}</span>{/if}
          </button>
        {/if}
      </div>
    </header>
    {#if previewMenu}
      <ContextMenu items={previewItems} x={previewMenu.x} y={previewMenu.y} label="Previews" onClose={() => (previewMenu = null)} />
    {/if}
    <Timeline {buffer} />
    <Composer meta={m} />
  </section>
  {#if showNicklist}
    <Nicklist {buffer} />
  {/if}
</div>

<style>
  .view {
    display: grid;
    grid-template-columns: 1fr;
    height: 100%;
    min-width: 0;
  }
  .view.with-nicklist {
    grid-template-columns: 1fr var(--nicklist-w);
  }
  @media (max-width: 900px) {
    .view.with-nicklist {
      grid-template-columns: 1fr;
    }
    .view.with-nicklist :global(.nicklist) {
      display: none;
    }
  }
  .main {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px 10px 18px;
    border-bottom: 1px solid var(--border);
    min-height: 56px;
    background: color-mix(in oklab, var(--bg) 92%, transparent);
  }
  .title-block {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  h1 {
    margin: 0;
    font-size: 1.07em;
    font-weight: 700;
    display: flex;
    align-items: baseline;
    gap: 6px;
    white-space: nowrap;
  }
  .glyph {
    color: var(--fg-faint);
    margin-right: -3px;
  }
  .modes {
    font-size: 0.72em;
    font-weight: 600;
    color: var(--fg-faint);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 0 5px;
  }
  .topic {
    text-align: left;
    color: var(--fg-muted);
    font-size: 0.86em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .topic.open {
    white-space: normal;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .actions .icon-btn {
    width: auto;
    padding: 0 8px;
    gap: 5px;
    display: inline-flex;
  }
  .count {
    font-size: 0.8em;
    font-weight: 600;
  }
  .pill {
    font-size: 0.78em;
    font-weight: 650;
    padding: 3px 10px;
    border-radius: 999px;
  }
  .pill.warn {
    color: var(--warn);
    background: color-mix(in oklab, var(--warn) 14%, transparent);
  }
</style>
