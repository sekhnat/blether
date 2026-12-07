<script lang="ts" module>
  export interface MenuItem {
    label: string;
    icon?: string;
    disabled?: boolean;
    /** Stable hook for tests and custom CSS. */
    id?: string;
    onSelect: () => void;
  }
</script>

<script lang="ts">
  // A popup menu anchored to a point (a button's corner or a right-click position).
  // Closes on Escape, on a click outside, and after an item is chosen. Arrow keys move
  // between items while the menu is open; they are not global shortcuts.
  import { onMount, tick } from 'svelte';
  import Icon from './Icon.svelte';

  let {
    items,
    x,
    y,
    label = 'Menu',
    onClose,
  }: { items: MenuItem[]; x: number; y: number; label?: string; onClose: () => void } = $props();

  let el: HTMLDivElement;
  let pos = $state({ left: 0, top: 0 });

  onMount(() => {
    // Keep the menu inside the window.
    const r = el.getBoundingClientRect();
    pos = {
      left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)),
      top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)),
    };
    tick().then(() => el.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus());
    const outside = (e: PointerEvent) => {
      if (!el.contains(e.target as Node)) onClose();
    };
    // Registered after the opening click has finished propagating.
    const t = setTimeout(() => window.addEventListener('pointerdown', outside, true));
    return () => {
      clearTimeout(t);
      window.removeEventListener('pointerdown', outside, true);
    };
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const buttons = [...el.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(i + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length]?.focus();
  }

  function choose(item: MenuItem) {
    onClose();
    item.onSelect();
  }
</script>

<div class="menu" role="menu" aria-label={label} tabindex="-1" bind:this={el} style:left="{pos.left}px" style:top="{pos.top}px" onkeydown={onKey}>
  {#each items as item (item.label)}
    <button role="menuitem" data-menu-item={item.id} disabled={item.disabled} onclick={() => choose(item)}>
      {#if item.icon}<Icon name={item.icon} size={15} />{/if}
      <span>{item.label}</span>
    </button>
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 60;
    min-width: 200px;
    padding: 4px;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--shadow);
    animation: pop 120ms var(--ease);
  }
  button {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 10px;
    border-radius: 7px;
    text-align: left;
    color: var(--fg);
  }
  button:hover:not(:disabled),
  button:focus-visible {
    background: var(--bg-hover);
    outline: none;
  }
  button:disabled {
    color: var(--fg-faint);
  }
</style>
