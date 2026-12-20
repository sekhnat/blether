<script lang="ts">
  import { modal } from '../lib/dialog';
  // WeeChat started without its /secure passphrase (weechat-headless never asks), so what it
  // keeps in its secured data (IRC and SASL passwords…) is missing until it is decrypted.
  // Blether runs `/secure decrypt` with what is typed here.
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import { app } from '../lib/app.svelte';
  import type { SecurePrompt } from '../lib/types';
  import type { ForConn } from '../lib/app.svelte';
  import { ANDROID } from '../lib/platform';

  let { prompt }: { prompt: ForConn<SecurePrompt> } = $props();

  let passphrase = $state('');
  let save = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let input: HTMLInputElement;
  onMount(() => input.focus());

  async function submit(e: Event) {
    e.preventDefault();
    if (!passphrase || busy) return;
    busy = true;
    error = null;
    try {
      await app.answerSecurePrompt(prompt, passphrase, save);
    } catch (err) {
      error = String(err);
      busy = false;
      input?.select();
    }
  }
  const later = () => {
    if (!busy) app.answerSecurePrompt(prompt, null, false).catch(() => (app.securePrompt = null));
  };
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      later();
    }
  }}
>
  <div class="dialog secure-prompt" role="alertdialog" use:modal aria-label="Unlock WeeChat's secured data" data-secure-prompt>
    <form onsubmit={submit}>
      <h2><Icon name="shield" /> Unlock WeeChat's secured data</h2>
      <p>
        The WeeChat of <strong>{prompt.profile_name}</strong> started without its <code>/secure</code> passphrase, so the
        passwords it keeps there (IRC servers, SASL…) cannot be used. Enter the passphrase to decrypt them.
      </p>
      {#if prompt.retry}
        <p class="bad" data-secure-retry>The passphrase saved for this connection was not accepted, and was removed.</p>
      {/if}
      <input
        class="input"
        type="password"
        autocomplete="off"
        bind:value={passphrase}
        bind:this={input}
        disabled={busy}
        aria-label="WeeChat's passphrase"
        data-secure-passphrase
      />
      {#if error}<p class="bad" role="alert" data-secure-error>{error}</p>{/if}
      <label class="check">
        <input type="checkbox" bind:checked={save} disabled={busy} data-secure-save />
        <span>Remember it{ANDROID ? ' on this device' : prompt.storage === 'keyring' ? ' in the keyring' : ''}, and decrypt without asking</span>
      </label>
      {#if save}
        <div class="warning" role="note">
          <Icon name="shield" size={16} />
          <div>
            {#if ANDROID}
              <p>
                It is encrypted with a key kept in Android's Keystore, readable only by Blether. Anyone who can use this phone
                unlocked could still decrypt WeeChat's secured data with it.
              </p>
            {:else}
              <p>
                Anyone who can unlock your keyring, or any program running as you while it is unlocked, can read this passphrase,
                and with WeeChat's <code>sec.conf</code> the passwords it protects.
              </p>
              {#if prompt.storage === 'file'}
                <p class="strong">
                  No keyring is available: it will be saved <em>unencrypted</em> in <code>~/.config/blether/secrets.json</code>
                  (readable only by your user).
                </p>
              {/if}
            {/if}
            <p>It is saved only once WeeChat accepts it. Edit the connection to forget it.</p>
          </div>
        </div>
      {/if}
      <p class="hint">
        IRC servers that already connected without their secured password need <code>/reconnect</code> afterwards.
      </p>
      <div class="actions">
        <button type="button" class="btn" onclick={later} disabled={busy} data-secure-later>Not now</button>
        <button class="btn primary" disabled={!passphrase || busy} data-secure-decrypt>{busy ? 'Decrypting…' : 'Decrypt'}</button>
      </div>
    </form>
  </div>
</div>

<style>
  .secure-prompt {
    width: min(460px, calc(100vw - 32px));
  }
  form {
    padding: 18px 20px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 1.1em;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  p {
    margin: 0;
    color: var(--fg-muted);
    line-height: 1.45;
  }
  .bad {
    color: var(--danger);
  }
  .hint {
    font-size: 0.85em;
    color: var(--fg-faint);
  }
  .check {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .check input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
    flex: none;
  }
  .warning {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--warn);
    border-radius: 10px;
    color: var(--warn);
    font-size: 0.9em;
  }
  .warning :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .warning div {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .warning .strong {
    color: var(--warn);
    font-weight: 600;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
