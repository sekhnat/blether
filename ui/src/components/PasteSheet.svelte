<script lang="ts">
  // Asked before text that would become several IRC messages is sent (paste_confirm_lines).
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';

  const ask = $derived(app.pasteAsk!);
  let ok = $state<HTMLButtonElement>();
  onMount(() => ok?.focus());

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      ask.cancel();
    } else if (e.key === 'Enter') {
      // Handled here so the Enter does not reach the message box focused after closing.
      e.preventDefault();
      e.stopPropagation();
      if (e.target instanceof HTMLButtonElement) e.target.click();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && ask.cancel()} onkeydown={onKey}>
  <div class="dialog sheet" role="alertdialog" aria-label="Several lines" aria-describedby="paste-message" data-paste-sheet>
    <h2>This text has {ask.lines} lines.</h2>
    <p id="paste-message">This buffer takes one line per message, so it would be sent as {ask.lines} messages.</p>
    <footer>
      <button class="btn" onclick={() => ask.cancel()} data-paste-cancel>Cancel</button>
      <button class="btn primary" bind:this={ok} onclick={() => ask.send()} data-paste-send>Send as {ask.lines} messages</button>
    </footer>
  </div>
</div>

<style>
  .sheet {
    width: min(440px, calc(100vw - 32px));
    padding: 18px 20px 16px;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 1.1em;
  }
  p {
    margin: 0;
    color: var(--fg-muted);
    font-size: 0.92em;
    line-height: 1.4;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 14px;
  }
</style>
