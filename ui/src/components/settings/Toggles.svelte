<script lang="ts">
  import type { Prefs } from '../../lib/types';
  import type { Toggle } from './toggles';

  let { prefs = $bindable(), list = [] }: { prefs: Prefs; list?: Toggle[] } = $props();
</script>

{#each list as t (t.key)}
  {@const off = !!t.needs && !prefs[t.needs]}
  <label class="row" class:disabled={off} data-setting={t.key}>
    <span>{t.label}{#if t.help}<small>{t.help}</small>{/if}</span>
    {#if off}
      <input type="checkbox" checked={false} disabled />
    {:else}
      <input type="checkbox" bind:checked={prefs[t.key]} />
    {/if}
  </label>
{/each}
