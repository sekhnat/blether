<script lang="ts">
  import { backdrop, modal } from '../lib/dialog';
  // The first time the window is closed (with a tray available): keep running or quit.
  import { onMount } from 'svelte';
  import { app } from '../lib/app.svelte';

  let remember = $state(true);
  let keep: HTMLButtonElement;
  onMount(() => keep.focus());
  // One per dialog: two open at once (one over the other) must not share it.
  const uid = $props.id();
  const messageId = `${uid}-message`;
</script>

<div class="backdrop" use:backdrop={{ close: () => app.closeChoice(null, false) }}>
  <div class="dialog close-ask" role="alertdialog" use:modal aria-label="Keep Blether running?" aria-describedby={messageId} data-close-ask>
    <h2>Keep Blether running?</h2>
    <p id={messageId}>
      Closing the window can keep Blether in the system tray, so you stay connected and still get notifications. Click the tray
      icon to bring the window back; right-click it to quit.
    </p>
    <label class="check">
      <input type="checkbox" bind:checked={remember} data-close-remember />
      <span>Remember my choice <small>(change it in Settings → Connection)</small></span>
    </label>
    <div class="actions">
      <button class="btn" onclick={() => app.closeChoice(false, remember)} data-close-quit>Quit</button>
      <button class="btn primary" bind:this={keep} onclick={() => app.closeChoice(true, remember)} data-close-keep>
        Keep running in tray
      </button>
    </div>
  </div>
</div>

<style>
  .close-ask {
    width: min(440px, calc(100vw - 32px));
    padding: 18px 20px 16px;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 1.1em;
  }
  p {
    margin: 0 0 14px;
    color: var(--fg-muted);
    line-height: 1.45;
  }
  .check {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 16px;
  }
  .check input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
  }
  .check small {
    color: var(--fg-faint);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
