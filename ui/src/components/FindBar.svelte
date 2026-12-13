<script lang="ts">
  // Find in the buffer (Ctrl+F): over the timeline, it finds a word in the loaded lines; the
  // Timeline highlights the matches and brings the one shown into view.
  import { app } from '../lib/app.svelte';
  import { platformText } from '../lib/platform';
  import Icon from './Icon.svelte';

  let input: HTMLInputElement;
  $effect(() => {
    void app.findFocus;
    input?.focus();
    input?.select();
  });

  const query = $derived(app.find?.query ?? '');
  const count = $derived(app.findHits.length);

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      app.findStep(e.shiftKey ? 1 : -1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      app.closeFind();
    }
  }
</script>

<div class="find" role="search" aria-label="Find in this buffer" data-find>
  <Icon name="search" size={15} />
  <input
    bind:this={input}
    value={query}
    oninput={(e) => app.setFindQuery(e.currentTarget.value)}
    onkeydown={onKey}
    placeholder="Find in this buffer"
    aria-label="Find in this buffer"
    enterkeyhint="search"
  />
  <span class="count" aria-live="polite" data-find-count>
    {#if !query.trim()}{:else if count}{app.findAt + 1} of {count}{:else}No matches{/if}
  </span>
  <button class="icon-btn" title={platformText('Older (Enter)')} aria-label="Older match" disabled={!count} onclick={() => app.findStep(-1)} data-find-older>
    <Icon name="chevronUp" size={15} />
  </button>
  <button class="icon-btn" title={platformText('Newer (Shift+Enter)')} aria-label="Newer match" disabled={!count} onclick={() => app.findStep(1)} data-find-newer>
    <Icon name="chevron" size={15} />
  </button>
  <button class="more" disabled={!query.trim()} onclick={() => app.findOlder()} data-find-search>Search older<span class="wide"> messages</span></button>
  <button class="icon-btn" title={platformText('Close (Esc)')} aria-label="Close" onclick={() => app.closeFind()} data-find-close>
    <Icon name="x" size={15} />
  </button>
</div>

<style>
  .find {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px 6px 14px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-elev);
    color: var(--fg-muted);
  }
  input {
    flex: 1;
    min-width: 0;
    padding: 5px 4px;
    border: none;
    outline: none;
    background: none;
    color: var(--fg);
    font: inherit;
  }
  .count {
    flex: none;
    font-size: 0.85em;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .more {
    flex: none;
    padding: 4px 8px;
    border-radius: 6px;
    font-size: 0.85em;
    color: var(--accent);
    white-space: nowrap;
  }
  .more:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  @media (max-width: 600px) {
    .wide {
      display: none;
    }
  }
  .more:disabled {
    opacity: 0.5;
  }
  .icon-btn:disabled {
    opacity: 0.4;
  }
</style>
