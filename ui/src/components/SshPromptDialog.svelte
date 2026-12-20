<script lang="ts">
  import { modal } from '../lib/dialog';
  // ssh asks for a password or key passphrase (Over SSH connections). Shown over everything,
  // because it can come during a background reconnect as well as from the connect screen.
  import { onMount } from 'svelte';
  import Icon from './Icon.svelte';
  import { app } from '../lib/app.svelte';
  import type { SshPrompt } from '../lib/types';
  import type { ForConn } from '../lib/app.svelte';
  import { ANDROID } from '../lib/platform';

  let { prompt }: { prompt: ForConn<SshPrompt> } = $props();

  let secret = $state('');
  let save = $state(false);
  let input: HTMLInputElement;
  onMount(() => input.focus());

  const what = $derived(prompt.kind === 'passphrase' ? 'passphrase' : 'password');
  const title = $derived(
    prompt.kind === 'passphrase' ? 'SSH key passphrase' : prompt.kind === 'password' ? 'SSH password' : 'SSH login',
  );

  function submit(e: Event) {
    e.preventDefault();
    app.answerSshPrompt(prompt, secret, prompt.can_save && save);
  }
  const cancel = () => app.answerSshPrompt(prompt, null, false);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      cancel();
    }
  }}
>
  <div class="dialog ssh-prompt" role="dialog" use:modal aria-label={title} data-ssh-prompt={prompt.kind}>
    <form onsubmit={submit}>
      <h2><Icon name="key" /> {title}</h2>
      <p>
        {#if prompt.profile_name === prompt.destination}
          Connecting to <code>{prompt.destination}</code>.
        {:else}
          <strong>{prompt.profile_name}</strong> connects through <code>{prompt.destination}</code>.
        {/if}
        {#if prompt.kind === 'passphrase'}
          Enter the passphrase for the key{#if prompt.key}&nbsp;<code class="path">{prompt.key}</code>{/if}.
        {:else if prompt.kind === 'password'}
          The server asks for your account password.
        {:else}
          The server asks:
        {/if}
      </p>
      {#if prompt.kind === 'other'}<pre class="asked">{prompt.text}</pre>{/if}
      {#if prompt.retry}
        <p class="bad" data-ssh-retry>
          {prompt.kind === 'other' ? 'That was not accepted.' : `That ${what} was not accepted. Try again.`}
        </p>
      {/if}
      <input
        class="input"
        type="password"
        autocomplete="off"
        bind:value={secret}
        bind:this={input}
        aria-label={title}
      />
      {#if prompt.can_save}
        <label class="check">
          <input type="checkbox" bind:checked={save} data-ssh-save />
          <span>Save {what}{ANDROID ? ' on this device' : prompt.storage === 'keyring' ? ' in keyring' : ''}</span>
        </label>
        {#if save}
          <div class="warning" role="note" data-ssh-warning>
            <Icon name="shield" size={16} />
            <div>
              {#if ANDROID}
                <p>
                  It is encrypted with a key kept in Android's Keystore, readable only by Blether. Anyone who can use this phone
                  unlocked could still connect with it{prompt.kind === 'passphrase' ? ', and the key works on every server that accepts it' : ''}.
                </p>
              {:else if prompt.kind === 'passphrase'}
                <p>
                  Anyone who can unlock your keyring, or any program running as you while it is unlocked, can read this
                  passphrase and use your SSH key on every server that accepts it, not only this one. Loading the key into an
                  <code>ssh-agent</code> is safer.
                </p>
              {:else}
                <p>
                  Anyone who can unlock your keyring, or any program running as you while it is unlocked, can read this password
                  and log in to <code>{prompt.destination}</code> as you.
                </p>
              {/if}
              {#if prompt.storage === 'file' && !ANDROID}
                <p class="strong" data-ssh-file-storage>
                  No keyring is available: it will be saved <em>unencrypted</em> in <code>~/.config/blether/secrets.json</code>
                  (readable only by your user).
                </p>
              {/if}
              <p>It is saved only once the connection works. Edit the connection to forget it.</p>
            </div>
          </div>
        {:else}
          <p class="hint">Without saving, it is kept in memory until you disconnect or quit Blether.</p>
        {/if}
      {/if}
      <div class="actions">
        <button type="button" class="btn" onclick={cancel}>Cancel</button>
        <button class="btn primary" disabled={!secret}>Connect</button>
      </div>
    </form>
  </div>
</div>

<style>
  .ssh-prompt {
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
  .path {
    word-break: break-all;
  }
  .asked {
    margin: 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg);
    font-family: var(--font-mono);
    white-space: pre-wrap;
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
