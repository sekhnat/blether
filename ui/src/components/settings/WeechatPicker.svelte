<script lang="ts">
  // Which connected WeeChat a section manages (Networks, WeeChat options, Scripts): the one of
  // the buffer shown, or another one chosen here when several are connected.
  import { app } from '../../lib/app.svelte';

  let { profileId = $bindable() }: { profileId: string | null } = $props();

  const connected = $derived(app.conns.filter((c) => c.status.state === 'connected'));
  $effect(() => {
    if (!connected.some((c) => c.profileId === profileId)) {
      profileId = connected.find((c) => c.profileId === app.profileId)?.profileId ?? connected[0]?.profileId ?? null;
    }
  });
</script>

{#if connected.length > 1}
  <label class="row" data-weechat-picker>
    <span>WeeChat<small>The connection whose WeeChat this changes.</small></span>
    <select class="text" bind:value={profileId}>
      {#each connected as c (c.profileId)}
        <option value={c.profileId}>{app.profileById(c.profileId)?.name ?? c.profileId}</option>
      {/each}
    </select>
  </label>
{:else if !connected.length}
  <p class="hint" data-weechat-none>Connect to a WeeChat first.</p>
{/if}
