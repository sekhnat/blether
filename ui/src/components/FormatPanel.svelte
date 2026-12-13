<script lang="ts">
  // Formatting for the message box (IRC buffers): bold and the other toggles, the 16 IRC
  // colours for the text or its background, and the code that ends them all. The box keeps
  // its focus and selection (the buttons take no focus), so a touch keyboard stays up.
  import { onMount } from 'svelte';
  import { cssColor } from '../lib/colors';
  import { MIRC_COLORS, type FormatAction, type Toggle } from '../lib/ircformat';
  import { platformText } from '../lib/platform';

  let { onformat, onclose }: { onformat: (a: FormatAction) => void; onclose: () => void } = $props();

  let background = $state(false);
  let panel: HTMLDivElement;

  onMount(() => {
    const away = (e: PointerEvent) => {
      if (!panel.contains(e.target as Node) && !(e.target as Element).closest?.('[data-format]')) onclose();
    };
    // Escape (and Android's Back) where the message box, which closes it itself, has no focus.
    const escape = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) onclose();
    };
    document.addEventListener('pointerdown', away, true);
    window.addEventListener('keydown', escape);
    return () => {
      document.removeEventListener('pointerdown', away, true);
      window.removeEventListener('keydown', escape);
    };
  });

  const TOGGLES: { what: Toggle; label: string; title: string }[] = [
    { what: 'bold', label: 'B', title: 'Bold (Ctrl+B)' },
    { what: 'italic', label: 'I', title: 'Italic (Ctrl+I)' },
    { what: 'underline', label: 'U', title: 'Underline (Ctrl+U)' },
    { what: 'strike', label: 'S', title: 'Strikethrough' },
    { what: 'reverse', label: 'R', title: 'Reverse (swap text and background colours)' },
  ];

  const NAMES = [
    'White',
    'Black',
    'Blue',
    'Green',
    'Red',
    'Brown',
    'Purple',
    'Orange',
    'Yellow',
    'Light green',
    'Teal',
    'Cyan',
    'Light blue',
    'Pink',
    'Grey',
    'Light grey',
  ];

  // In background mode the text keeps its colour (99: default).
  const pick = (n: number) => onformat(background ? { kind: 'colour', fg: 99, bg: n } : { kind: 'colour', fg: n });
  const keep = (e: PointerEvent) => e.preventDefault();
</script>

<div class="format-panel" role="dialog" aria-label="Formatting" data-format-panel bind:this={panel}>
  <div class="row" role="toolbar" aria-label="Style">
    {#each TOGGLES as t (t.what)}
      <button
        type="button"
        class="tog {t.what}"
        title={platformText(t.title)}
        aria-label={platformText(t.title)}
        data-format-toggle={t.what}
        onpointerdown={keep}
        onclick={() => onformat({ kind: 'toggle', what: t.what })}>{t.label}</button
      >
    {/each}
    <button
      type="button"
      class="tog reset"
      title="End all formatting"
      aria-label="End all formatting"
      data-format-reset
      onpointerdown={keep}
      onclick={() => onformat({ kind: 'reset' })}>Plain</button
    >
  </div>
  <div class="row target" role="radiogroup" aria-label="Colour for">
    <button type="button" role="radio" aria-checked={!background} class:on={!background} onpointerdown={keep} onclick={() => (background = false)}
      >Text</button
    >
    <button type="button" role="radio" aria-checked={background} class:on={background} onpointerdown={keep} onclick={() => (background = true)} data-format-background
      >Background</button
    >
  </div>
  <div class="swatches" role="group" aria-label="Colours">
    {#each MIRC_COLORS as name, n (name)}
      <button
        type="button"
        class="swatch"
        style:background={cssColor(name)}
        title="{NAMES[n]} ({String(n).padStart(2, '0')})"
        aria-label={NAMES[n]}
        data-format-colour={n}
        onpointerdown={keep}
        onclick={() => pick(n)}
      ></button>
    {/each}
    <button
      type="button"
      class="swatch none"
      title="Default colours"
      aria-label="Default colours"
      data-format-colour="default"
      onpointerdown={keep}
      onclick={() => onformat({ kind: 'colour', fg: null })}
    ></button>
  </div>
</div>

<style>
  .format-panel {
    position: absolute;
    right: calc(16px * var(--k-composer, 1));
    bottom: 100%;
    z-index: 30;
    width: min(300px, calc(100vw - 32px));
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border-radius: 12px;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
  }
  .row {
    display: flex;
    gap: 4px;
  }
  .row button {
    flex: 1;
    height: 32px;
    border-radius: 7px;
    color: var(--fg-muted);
  }
  .row button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .tog {
    font-weight: 600;
  }
  .tog.bold {
    font-weight: 800;
  }
  .tog.italic {
    font-style: italic;
  }
  .tog.underline {
    text-decoration: underline;
  }
  .tog.strike {
    text-decoration: line-through;
  }
  .tog.reverse {
    background: var(--fg-muted);
    color: var(--bg-elev);
  }
  .tog.reverse:hover {
    background: var(--fg);
    color: var(--bg-elev);
  }
  .tog.reset {
    flex: 1.6;
    font-weight: 500;
    font-size: 0.88em;
  }
  .target button {
    height: 28px;
    font-size: 0.85em;
  }
  .target button.on {
    background: var(--bg-elev-2);
    color: var(--fg);
    box-shadow: inset 0 0 0 1px var(--border);
  }
  .swatches {
    display: grid;
    grid-template-columns: repeat(9, 1fr);
    gap: 5px;
  }
  .swatch {
    aspect-ratio: 1;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
  }
  .swatch:hover {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* Default: no colour, crossed out. */
  .swatch.none {
    background: linear-gradient(to top right, transparent calc(50% - 1px), var(--danger) 50%, transparent calc(50% + 1px)), var(--bg-input);
  }
  /* A phone: across the box. */
  :global(html[data-platform='android']) .format-panel {
    left: calc(16px * var(--k-composer, 1));
    width: auto;
  }
  :global(html[data-platform='android']) .row button {
    height: 40px;
  }
</style>
