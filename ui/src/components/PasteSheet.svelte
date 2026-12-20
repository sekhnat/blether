<script lang="ts">
  import { modal } from '../lib/dialog';
  // Asked before text that would become several IRC messages is sent (paste_confirm_lines),
  // and for long pasted text, which can be uploaded instead (paste_upload_lines).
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
  // One per dialog: two open at once (one over the other) must not share it.
  const uid = $props.id();
  const messageId = `${uid}-message`;
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && ask.cancel()} onkeydown={onKey}>
  <div class="dialog sheet" role="alertdialog" use:modal aria-label="Long text" aria-describedby={messageId} data-paste-sheet>
    <h2>{ask.lines > 1 ? `This text has ${ask.lines} lines.` : `This text is ${Math.ceil(ask.bytes / 1024)} KB.`}</h2>
    <p id={messageId}>
      {#if ask.messages > 1}This buffer takes one line per message, so it would be sent as {ask.messages} messages.{/if}
      {#if ask.offerUpload}It can be uploaded instead, encrypted, and sent as a link.{/if}
    </p>
    <footer>
      <button class="btn" onclick={() => ask.cancel()} data-paste-cancel>Cancel</button>
      {#if ask.offerUpload}<button class="btn" onclick={() => ask.upload()} data-paste-upload>Upload as a link</button>{/if}
      <button class="btn primary" bind:this={ok} onclick={() => ask.send()} data-paste-send>
        {ask.messages > 1 ? `Send as ${ask.messages} messages` : 'Send'}
      </button>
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
