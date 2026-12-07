<script lang="ts">
  // In-app confirmation (never window.confirm, which blocks the webview).
  import { onMount } from 'svelte';

  let {
    title,
    message,
    confirmLabel = 'OK',
    onConfirm,
    onCancel,
  }: { title: string; message: string; confirmLabel?: string; onConfirm: () => void; onCancel: () => void } = $props();

  let ok: HTMLButtonElement;
  onMount(() => ok.focus());
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onclick={(e) => e.target === e.currentTarget && onCancel()}
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onCancel();
    }
  }}
>
  <div class="dialog confirm" role="alertdialog" aria-label={title} aria-describedby="confirm-message">
    <h2>{title}</h2>
    <p id="confirm-message">{message}</p>
    <div class="actions">
      <button class="btn" onclick={onCancel}>Cancel</button>
      <button class="btn primary" bind:this={ok} onclick={onConfirm}>{confirmLabel}</button>
    </div>
  </div>
</div>

<style>
  .confirm {
    width: min(420px, calc(100vw - 32px));
    padding: 18px 20px 16px;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 1.1em;
  }
  p {
    margin: 0 0 16px;
    color: var(--fg-muted);
    line-height: 1.45;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
