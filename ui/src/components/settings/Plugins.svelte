<script lang="ts">
  // Settings → Plugins: WeeChat's plugins (/plugin), loaded or not, loaded, unloaded and reloaded,
  // and whether WeeChat loads each when it starts (weechat.plugin.autoload).
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Plugin, Plugins } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let data = $state<Plugins | null>(null);
  let error = $state<string | null>(null);
  let busy = $state<Record<string, boolean>>({});

  /** What WeeChat's own plugins do. */
  const ABOUT: Record<string, string> = {
    alias: 'Aliases: commands of your own',
    buflist: "WeeChat's own buffer list (in its terminal interface)",
    charset: 'Text in other character sets than UTF-8',
    exec: 'Runs programs (/exec)',
    fifo: 'Commands sent to WeeChat through a pipe',
    fset: "WeeChat's own options buffer (/fset)",
    guile: 'Scripts in Scheme',
    irc: 'IRC: every network, channel and private chat',
    javascript: 'Scripts in JavaScript',
    logger: 'Logs of the buffers on disk',
    lua: 'Scripts in Lua',
    perl: 'Scripts in Perl',
    php: 'Scripts in PHP',
    python: 'Scripts in Python',
    relay: 'The relay Blether talks to WeeChat through',
    ruby: 'Scripts in Ruby',
    script: "Installs scripts from WeeChat's repository (/script)",
    spell: 'Spell checking',
    tcl: 'Scripts in Tcl',
    trigger: 'Triggers: commands run when something happens',
    typing: 'Tells others when you are typing',
    xfer: 'File transfers and direct chats (DCC)',
  };
  /** Unloading these closes buffers or cuts something off: asked first. */
  const WARN: Record<string, string> = {
    irc: 'Every IRC buffer closes and every network disconnects.',
    alias: 'Your aliases stop working until it is loaded again.',
    trigger: 'Triggers stop running, among them those that hide passwords you type.',
    script: 'Scripts can no longer be installed or removed.',
  };

  async function load() {
    if (!profileId) return;
    try {
      data = await invoke<Plugins>('plugins', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    data = null;
    error = null;
    load();
  });

  async function run(name: string, what: () => Promise<unknown>, check?: () => string | null) {
    busy = { ...busy, [name]: true };
    error = null;
    try {
      await what();
      await new Promise((r) => setTimeout(r, 300));
      await load();
      error = check?.() ?? null;
    } catch (e) {
      error = String(e);
    }
    busy = { ...busy, [name]: false };
  }

  const loadedNow = (name: string) => !!data?.plugins.find((p) => p.name === name)?.loaded;

  function act(p: Plugin, action: 'load' | 'unload' | 'reload') {
    const go = () =>
      run(
        p.name,
        () => invoke('plugin_action', { profileId, action, name: p.name }),
        () => (action === 'load' && !loadedNow(p.name) ? `WeeChat could not load ${p.name}: its core buffer says why.` : null),
      );
    const warning = action === 'reload' && p.name === 'relay' ? 'Blether is cut off from WeeChat for a moment, and connects again.' : action === 'unload' ? WARN[p.name] : null;
    if (!warning) return go();
    app.ask = { title: `${action === 'reload' ? 'Reload' : 'Unload'} ${p.name}?`, message: warning, confirmLabel: action === 'reload' ? 'Reload' : 'Unload', danger: true, onConfirm: go };
  }
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    WeeChat's plugins (<code>/plugin</code>): IRC, the relay, scripting languages… Those switched off under “At start” are not loaded when WeeChat
    starts.
  </p>
  {#if error}<p class="note error" data-plugins-error>{error}</p>{/if}
  {#if !data}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    {#each data.plugins as p (p.name)}
      <div class="row" data-plugin={p.name}>
        <span
          ><b>{p.name}</b> <span class="state" class:on={p.loaded} data-plugin-state>{p.loaded ? 'Loaded' : 'Not loaded'}</span><small>{ABOUT[p.name] ?? ''}</small></span
        >
        <span class="buttons">
          <label class="autoload" title="Load it when WeeChat starts"
            ><input
              type="checkbox"
              checked={p.autoload}
              disabled={busy[p.name] || p.name === 'relay'}
              onchange={(e) => run(p.name, () => invoke('set_plugin_autoload', { profileId, name: p.name, on: e.currentTarget.checked }))}
              data-plugin-autoload
            /> At start</label
          >
          {#if p.loaded}
            <button class="btn" disabled={busy[p.name]} onclick={() => act(p, 'reload')} data-plugin-reload>Reload</button>
            <button
              class="btn"
              disabled={busy[p.name] || p.name === 'relay'}
              title={p.name === 'relay' ? 'Blether talks to WeeChat through it' : undefined}
              onclick={() => act(p, 'unload')}
              data-plugin-unload>Unload</button
            >
          {:else}
            <button class="btn" disabled={busy[p.name]} onclick={() => act(p, 'load')} data-plugin-load>Load</button>
          {/if}
        </span>
      </div>
    {/each}
  {/if}
{/if}

<style>
  .state {
    font-size: 0.8em;
    color: var(--fg-faint);
    margin-left: 6px;
  }
  .state.on {
    color: var(--ok, var(--accent));
  }
  .autoload {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 0.88em;
    color: var(--fg-muted);
    white-space: nowrap;
  }
</style>
