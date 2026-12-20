<script lang="ts">
  import { modal } from '../lib/dialog';
  // In-app confirmation (never window.confirm, which blocks the webview).
  import { onMount } from 'svelte';

  let {
    title,
    message,
    confirmLabel = 'OK',
    danger = false,
    field,
    onConfirm,
    onCancel,
  }: {
    title: string;
    message: string;
    confirmLabel?: string;
    /** The action is destructive: the confirm button is red. */
    danger?: boolean;
    /** An optional text to type (a kick reason), passed to `onConfirm`. */
    field?: { label: string; value?: string; placeholder?: string };
    onConfirm: (value?: string) => void;
    onCancel: () => void;
  } = $props();
  // One per dialog: two open at once (one over the other) must not share it.
  const uid = $props.id();
  const messageId = `${uid}-message`;

  let ok: HTMLButtonElement;
  let input = $state<HTMLInputElement>();
  // svelte-ignore state_referenced_locally
  let value = $state(field?.value ?? '');
  onMount(() => (input ?? ok).focus());
  const confirm = () => onConfirm(field ? value : undefined);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onclick={(e) => e.target === e.currentTarget && onCancel()}
  onkeydowncapture={(e) => {
    // Enter held down to send a command must not go on to answer the question it raised.
    if (e.key === 'Enter' && e.repeat) e.preventDefault();
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onCancel();
    }
  }}
>
  <div class="dialog confirm" role="alertdialog" use:modal aria-label={title} aria-describedby={messageId}>
    <h2>{title}</h2>
    <p id={messageId}>{message}</p>
    {#if field}
      <label class="field">
        <span>{field.label}</span>
        <input
          class="text"
          bind:this={input}
          bind:value
          placeholder={field.placeholder}
          data-confirm-field
          onkeydown={(e) => e.key === 'Enter' && confirm()}
        />
      </label>
    {/if}
    <div class="actions">
      <button class="btn" onclick={onCancel}>Cancel</button>
      <button class="btn primary" class:danger bind:this={ok} data-confirm-ok onclick={confirm}>{confirmLabel}</button>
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
  .field {
    display: grid;
    gap: 6px;
    margin: 0 0 16px;
    color: var(--fg-muted);
  }
  .field input {
    height: 32px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--fg);
    outline: none;
  }
  .field input:focus {
    border-color: var(--accent);
  }
  .btn.danger {
    background: var(--danger);
    border-color: var(--danger);
    color: var(--danger-fg, #fff);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
