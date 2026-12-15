<script lang="ts">
  // Settings → Triggers: WeeChat's triggers (/trigger), which run commands or change text when
  // something happens: listed, switched on and off, restarted, added, edited and deleted;
  // WeeChat's default ones restored; its monitor buffer opened.
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../../lib/app.svelte';
  import type { Trigger, Triggers } from '../../lib/types';
  import WeechatPicker from './WeechatPicker.svelte';

  let profileId = $state<string | null>(null);
  let data = $state<Triggers | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let form = $state<{ trigger: Trigger; old: string | null } | null>(null);
  let formError = $state<string | null>(null);

  /** Each kind, what sets it off, and what its arguments are. */
  const HOOKS: Record<string, { label: string; args: string; example: string }> = {
    signal: { label: 'A signal', args: 'Signal names, separated by ;', example: '*,irc_in_privmsg' },
    hsignal: { label: 'A signal with a hashtable', args: 'Signal names, separated by ;', example: 'irc_redirection_*' },
    modifier: { label: 'Text being changed (a modifier)', args: 'Modifier names, separated by ;', example: 'weechat_print' },
    line: { label: 'A line, before it is shown', args: 'Buffer type;buffer names;tags', example: 'formatted;irc.*;irc_privmsg' },
    print: { label: 'A line shown', args: 'Buffers;tags;message;strip colours', example: 'irc.*;irc_privmsg;*hello*' },
    command: { label: 'A new command', args: 'Command;description;arguments;their description;completion', example: 'hello;say hello' },
    command_run: { label: 'A command run', args: 'Commands, * for any text', example: '/away*' },
    timer: { label: 'A timer', args: 'Interval in ms;align on second;how many times (0: always)', example: '60000;0;0' },
    config: { label: 'An option changed', args: 'Option names', example: 'weechat.look.*' },
    focus: { label: 'A click (focus)', args: 'Area names', example: 'buffer_nicklist' },
    info: { label: 'An info asked', args: 'Info names', example: 'my_info' },
    info_hashtable: { label: 'An info with a hashtable', args: 'Info names', example: 'my_info' },
  };

  async function load() {
    if (!profileId) return;
    try {
      data = await invoke<Triggers>('triggers', { profileId });
    } catch (e) {
      error = String(e);
    }
  }
  $effect(() => {
    void profileId;
    data = null;
    error = null;
    form = null;
    load();
  });

  async function act(action: 'enable' | 'disable' | 'restart' | 'delete' | 'restore', name: string) {
    busy = true;
    error = null;
    try {
      await invoke('trigger_action', { profileId, action, name });
      await new Promise((r) => setTimeout(r, 150));
      await load();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  function remove(t: Trigger) {
    app.ask = {
      title: `Delete the trigger ${t.name}?`,
      message: data?.defaults.includes(t.name) ? 'It is one of WeeChat\'s own: Restore adds it back.' : 'It cannot be brought back.',
      confirmLabel: 'Delete',
      danger: true,
      onConfirm: () => act('delete', t.name),
    };
  }

  function edit(t: Trigger | null) {
    formError = null;
    form = {
      trigger: t ? { ...t } : { name: '', enabled: true, hook: 'print', arguments: '', conditions: '', regex: '', command: '', return_code: 'ok', post_action: 'none' },
      old: t?.name ?? null,
    };
  }

  async function save() {
    if (!form) return;
    busy = true;
    formError = null;
    try {
      await invoke('save_trigger', { profileId, trigger: { ...form.trigger, name: form.trigger.name.trim() }, old: form.old });
      form = null;
      await new Promise((r) => setTimeout(r, 150));
      await load();
    } catch (e) {
      formError = String(e);
    }
    busy = false;
  }

  /** Open WeeChat's trigger monitor (`/trigger monitor`), a buffer showing each trigger run. */
  async function monitor() {
    const core = app.allMetas.find((m) => m.name === 'core.weechat' && app.owner[m.id] === profileId);
    if (!core) return;
    await app.command(core.id, '/trigger monitor').catch((e) => (error = String(e)));
    for (let i = 0; i < 30; i++) {
      const m = app.allMetas.find((m) => m.name === 'trigger.monitor' && app.owner[m.id] === profileId);
      if (m) {
        app.settingsOpen = false;
        app.select(m.id);
        return;
      }
      await new Promise((r) => setTimeout(r, 100));
    }
  }

  const missing = $derived(data ? data.defaults.filter((d) => !data!.triggers.some((t) => t.name === d)) : []);
  const hookLabel = (h: string) => HOOKS[h]?.label ?? h;
</script>

<WeechatPicker bind:profileId />
{#if profileId}
  <p class="hint">
    Triggers (<code>/trigger</code>) run commands or change text when something happens: a line, a signal, a command, a timer… They run inside
    WeeChat.
  </p>
  {#if error}<p class="note error" data-triggers-error>{error}</p>{/if}
  {#if !data}
    <p class="hint">Asking WeeChat…</p>
  {:else}
    {#each data.triggers as t (t.name)}
      <div class="row" data-trigger={t.name}>
        <span
          ><b>{t.name}</b><small
            >{hookLabel(t.hook)}{t.arguments ? `: ${t.arguments}` : ''}{t.conditions ? ` · if ${t.conditions}` : ''}{t.command ? ` · runs ${t.command}` : ''}</small
          ></span
        >
        <span class="buttons">
          <input
            type="checkbox"
            checked={t.enabled}
            disabled={busy}
            onchange={(e) => act(e.currentTarget.checked ? 'enable' : 'disable', t.name)}
            aria-label={`Trigger ${t.name} on`}
            data-trigger-switch
          />
          <button class="btn" disabled={busy || !t.enabled} onclick={() => act('restart', t.name)} title="Hook it again (a timer starts over)" data-trigger-restart
            >Restart</button
          >
          <button class="btn" disabled={busy} onclick={() => edit(t)} data-trigger-edit>Edit…</button>
          <button class="btn danger" disabled={busy} onclick={() => remove(t)} data-trigger-delete>Delete</button>
        </span>
      </div>
    {/each}
    {#if !data.triggers.length}<p class="hint" data-triggers-none>No trigger.</p>{/if}

    {#if form}
      {@const hook = HOOKS[form.trigger.hook]}
      <div class="form" data-trigger-form>
        <h4 class="sub">{form.old ? `Edit ${form.old}` : 'New trigger'}</h4>
        <label class="row">
          <span>Name<small>One word, without dots.</small></span>
          <input class="text" bind:value={form.trigger.name} placeholder="hello" data-trigger-name />
        </label>
        <label class="row">
          <span>When<small>What sets it off.</small></span>
          <select class="text" bind:value={form.trigger.hook} data-trigger-hook>
            {#each Object.entries(HOOKS) as [h, about] (h)}<option value={h}>{about.label} ({h})</option>{/each}
          </select>
        </label>
        <label class="row">
          <span>Arguments<small>{hook?.args ?? ''}.</small></span>
          <input class="text" bind:value={form.trigger.arguments} placeholder={hook?.example ?? ''} data-trigger-arguments />
        </label>
        <label class="row">
          <span>Conditions<small>Evaluated (<code>${'{'}tg_displayed{'}'} == 1</code>); empty: always.</small></span>
          <input class="text" bind:value={form.trigger.conditions} data-trigger-conditions />
        </label>
        <label class="row">
          <span>Text changed<small>Regular expressions: <code>/regex/replacement/variable</code>; empty: none.</small></span>
          <input class="text" bind:value={form.trigger.regex} data-trigger-regex />
        </label>
        <label class="row">
          <span>Commands<small>Run each time, separated by <code>;</code>.</small></span>
          <input class="text" bind:value={form.trigger.command} placeholder="/print hello" data-trigger-command />
        </label>
        <label class="row">
          <span>Then<small>What WeeChat does next with what set it off.</small></span>
          <select class="text" bind:value={form.trigger.return_code} data-trigger-return>
            <option value="ok">Carry on (ok)</option>
            <option value="ok_eat">Stop it here (ok_eat)</option>
            <option value="error">Report an error (error)</option>
          </select>
        </label>
        <label class="row">
          <span>After it runs<small>Keep it, switch it off, or delete it.</small></span>
          <select class="text" bind:value={form.trigger.post_action} data-trigger-post>
            <option value="none">Keep it</option>
            <option value="disable">Switch it off</option>
            <option value="delete">Delete it</option>
          </select>
        </label>
        <label class="row">
          <span>On</span>
          <input type="checkbox" bind:checked={form.trigger.enabled} data-trigger-enabled />
        </label>
        {#if formError}<p class="note error" data-trigger-form-error>{formError}</p>{/if}
        <div class="row">
          <span></span>
          <span class="buttons">
            <button class="btn" onclick={() => (form = null)}>Cancel</button>
            <button class="btn" disabled={busy || !form.trigger.name.trim()} onclick={save} data-trigger-save>Save</button>
          </span>
        </div>
      </div>
    {:else}
      <div class="row">
        <span>Add a trigger<small>When something happens, run commands or change text.</small></span>
        <button class="btn" onclick={() => edit(null)} data-trigger-add>Add a trigger…</button>
      </div>
    {/if}
    {#each missing as name (name)}
      <div class="row" data-trigger-default={name}>
        <span>{name}<small>One of WeeChat's own triggers, deleted.</small></span>
        <button class="btn" disabled={busy} onclick={() => act('restore', name)} data-trigger-restore>Restore</button>
      </div>
    {/each}
    <div class="row">
      <span>Monitor<small>WeeChat's buffer showing each trigger as it runs, with its variables (<code>/trigger monitor</code>).</small></span>
      <button class="btn" onclick={monitor} data-triggers-monitor>Open the monitor</button>
    </div>
  {/if}
{/if}
