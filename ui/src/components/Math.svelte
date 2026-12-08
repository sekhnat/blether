<script lang="ts">
  import { tick } from 'svelte';
  import { REFLOW } from '../lib/format';
  import { renderMath } from '../lib/math';

  let { tex, display }: { tex: string; display: boolean } = $props();
  let html = $state<string | null>(null);
  let el = $state<HTMLElement>();

  $effect(() => {
    let live = true;
    renderMath(tex, display)
      .then(async (h) => {
        if (!live) return;
        html = h;
        // The formula changed the line's height after it was laid out: let the timeline
        // keep its position (stuck to the bottom, or anchored while paging).
        await tick();
        el?.dispatchEvent(new Event(REFLOW, { bubbles: true }));
        // Again once KaTeX's fonts are in.
        await document.fonts?.ready;
        if (live) el?.dispatchEvent(new Event(REFLOW, { bubbles: true }));
      })
      .catch(() => {});
    return () => (live = false);
  });

  const source = $derived(display ? `$$${tex}$$` : `\\(${tex}\\)`);
</script>

{#if html !== null}<span class="math" class:display bind:this={el}>{@html html}</span>{:else}<code class="math-src">{source}</code>{/if}

<style>
  .math.display {
    display: block;
    margin: 4px 0;
    overflow-x: auto;
  }
</style>
