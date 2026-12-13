<script lang="ts">
  // The emoji picker above the message box (desktop: phones have their keyboard's): the ones
  // used last, a search, and the emoji by group. A click puts one in the box.
  import { onMount } from 'svelte';
  import { loadEmoji, matchEmoji, recentEmoji, type EmojiData } from '../lib/emoji';

  let { onpick, onclose }: { onpick: (char: string) => void; onclose: () => void } = $props();

  let data = $state<EmojiData | null>(null);
  let query = $state('');
  let group = $state(0);
  const recent = recentEmoji();
  let panel: HTMLDivElement;
  let search: HTMLInputElement;

  onMount(() => {
    loadEmoji().then((d) => (data = d));
    search?.focus();
    const away = (e: PointerEvent) => {
      if (!panel.contains(e.target as Node) && !(e.target as Element).closest?.('[data-emoji-picker]')) onclose();
    };
    document.addEventListener('pointerdown', away, true);
    return () => document.removeEventListener('pointerdown', away, true);
  });

  const shown = $derived(!data ? [] : query.trim() ? matchEmoji(data.emoji, query.trim(), 160) : data.emoji.filter((e) => e.group === group));
  const names = $derived(new Map((data?.emoji ?? []).map((e) => [e.char, e])));
  const title = (char: string) => {
    const e = names.get(char);
    return e ? `${e.name}${e.codes[0] ? ` :${e.codes[0]}:` : ''}` : char;
  };
  /** A group's tab: its first emoji. */
  const groupIcon = (i: number) => data?.emoji.find((e) => e.group === i)?.char ?? '';

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    } else if (e.key === 'Enter' && shown[0]) {
      e.preventDefault();
      onpick(shown[0].char);
    }
  }
</script>

<div class="emoji-picker" role="dialog" aria-label="Emoji" data-emoji-panel bind:this={panel}>
  <input class="search" placeholder="Search emoji" aria-label="Search emoji" bind:value={query} bind:this={search} onkeydown={onKey} />
  {#if data}
    {#if !query.trim() && recent.length}
      <div class="label">Recent</div>
      <div class="grid" data-emoji-recent>
        {#each recent as char (char)}
          <button type="button" title={title(char)} data-emoji={char} onclick={() => onpick(char)}>{char}</button>
        {/each}
      </div>
    {/if}
    {#if !query.trim()}
      <div class="groups" role="tablist" aria-label="Groups">
        {#each data.groups as g, i (g)}
          <button type="button" role="tab" aria-selected={group === i} class:on={group === i} title={g} onclick={() => (group = i)}>{groupIcon(i)}</button>
        {/each}
      </div>
      <div class="label">{data.groups[group]}</div>
    {/if}
    <div class="grid list">
      {#each shown as e (e.char)}
        <button type="button" title={title(e.char)} data-emoji={e.char} onclick={() => onpick(e.char)}>{e.char}</button>
      {:else}
        <p class="none">No emoji for “{query}”.</p>
      {/each}
    </div>
  {/if}
</div>

<style>
  .emoji-picker {
    position: absolute;
    right: calc(16px * var(--k-composer, 1));
    bottom: 100%;
    z-index: 30;
    width: min(352px, calc(100vw - 32px));
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px;
    border-radius: 12px;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
  }
  .search {
    height: 30px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--fg);
  }
  .label {
    font-size: 0.78em;
    color: var(--fg-faint);
  }
  .groups {
    display: flex;
    justify-content: space-between;
  }
  .groups button {
    padding: 3px 5px;
    border-radius: 6px;
    opacity: 0.55;
    font-size: 1.05em;
  }
  .groups button.on {
    opacity: 1;
    background: var(--bg-elev-2);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 2px;
  }
  .grid.list {
    max-height: 220px;
    overflow: auto;
  }
  .grid button {
    font-size: 1.35em;
    line-height: 1.4;
    border-radius: 6px;
    font-family: 'Noto Color Emoji', 'Apple Color Emoji', 'Segoe UI Emoji', sans-serif;
  }
  .grid button:hover {
    background: var(--bg-hover);
  }
  .none {
    grid-column: 1 / -1;
    margin: 6px 0;
    color: var(--fg-muted);
    font-size: 0.88em;
  }
</style>
