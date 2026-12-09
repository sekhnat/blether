<script lang="ts">
  // The Abyss theme's gauge beside the timeline: the buffer's last 24 hours as a column of
  // dots, one an hour, oldest at the top; busy hours are bigger, hours with a mention glow.
  import { gauge } from '../lib/activity';
  import type { BufferState } from '../lib/store';

  let { buffer }: { buffer: BufferState } = $props();

  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(t);
  });

  const slots = $derived(gauge(buffer.lines, now));
  const total = $derived(slots.reduce((n, s) => n + s.count, 0));
  const mentions = $derived(slots.filter((s) => s.level === 3).length);
  const label = $derived(
    `Last 24 hours: ${total} message${total === 1 ? '' : 's'}` +
      (mentions ? `, mentions in ${mentions} hour${mentions === 1 ? '' : 's'}` : ''),
  );
</script>

<div class="gauge" role="img" aria-label={label} title={label} data-gauge>
  {#each slots as s (s.from)}
    <span class="dot l{s.level}"></span>
  {/each}
</div>

<style>
  .gauge {
    flex: none;
    width: 44px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    align-items: center;
    padding: 20px 0;
    border-left: 1px solid var(--border);
  }
  .dot {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--border-strong);
  }
  .dot.l1 {
    width: 5px;
    height: 5px;
    background: color-mix(in oklab, var(--accent) 35%, var(--border-strong));
  }
  .dot.l2 {
    width: 8px;
    height: 8px;
    background: var(--accent);
    box-shadow: 0 0 10px var(--accent);
  }
  .dot.l3 {
    width: 10px;
    height: 10px;
    background: var(--highlight-bar);
    box-shadow: 0 0 12px var(--highlight-bar);
  }
</style>
