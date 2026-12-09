<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { app } from '../lib/app.svelte';
  import { layout } from '../lib/layout.svelte';
  import { cssColor, nickHue } from '../lib/colors';
  import { nickSections } from '../lib/format';
  import type { BufferState } from '../lib/store';

  let { buffer }: { buffer: BufferState } = $props();
  let filter = $state('');

  const sections = $derived(
    nickSections(buffer.nicklist.groups, buffer.nicklist.nicks, buffer.meta.nicklist_case_sensitive).map((s) => ({
      ...s,
      nicks: filter ? s.nicks.filter((n) => n.name.toLowerCase().includes(filter.toLowerCase())) : s.nicks,
    })),
  );
  const total = $derived(buffer.nicklist.nicks.filter((n) => n.visible).length);

  /** Themes with member initials (lib/looks.ts `nickAvatars`): the nick's colour, or a hue from it. */
  const avaColor = (name: string, color: string | null) => cssColor(color) ?? `hsl(${nickHue(name)} 55% 50%)`;
  const initial = (name: string) => name.replace(/^[^\p{L}\p{N}]+/u, '').charAt(0).toUpperCase() || '?';

  function query(nick: string) {
    invoke('send_input', { bufferId: buffer.meta.id, text: `/query ${nick}` }).catch(() => {});
  }
</script>

<aside class="nicklist">
  <header>
    {#if app.look.nickHeader}
      <span>Members</span><span class="rule"></span><span class="total">{total}</span>
    {:else}
      <span>{total} {total === 1 ? 'member' : 'members'}</span>
    {/if}
  </header>
  {#if total > 12 || app.cyber}
    <input class="filter" placeholder="Filter" bind:value={filter} />
  {/if}
  <div class="scroll">
    {#each sections as s (s.group?.id ?? 0)}
      {#if s.nicks.length}
        <h4>{s.title} <span>{s.nicks.length}</span></h4>
        <ul>
          {#each s.nicks as n (n.id)}
            <li>
              <button
                onclick={() => {
                  app.insert(n.name);
                  layout.nicklistOpen = false;
                }}
                ondblclick={() => query(n.name)}
                title="Click to mention · double-click to open a private chat"
              >
                <span class="prefix" style={n.prefix_color ? `color:${cssColor(n.prefix_color)}` : ''}
                  >{app.cyber && !n.prefix.trim() ? '·' : n.prefix}</span
                >
                {#if app.look.nickAvatars}<span class="ava" style:--nc={avaColor(n.name, n.color)} aria-hidden="true" data-nick-avatar
                    >{initial(n.name)}</span
                  >{/if}
                <span class="name" style={n.color ? `color:${cssColor(n.color)}` : ''}>{n.name}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/each}
  </div>
</aside>

<style>
  .nicklist {
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--border);
    background: var(--bg-elev);
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
  }
  header {
    padding: 14px 14px 8px;
    font-size: 0.75em;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .filter {
    margin: 0 10px 8px;
    height: 28px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    outline: none;
    font-size: 0.88em;
  }
  .filter:focus {
    border-color: var(--accent);
  }
  .scroll {
    overflow-y: auto;
    overscroll-behavior: contain;
    flex: 1;
    min-height: 0;
    padding: 0 6px 12px;
  }
  h4 {
    margin: 10px 8px 4px;
    font-size: 0.72em;
    font-weight: 700;
    color: var(--fg-faint);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  h4 span {
    font-weight: 500;
    margin-left: 4px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li button {
    width: 100%;
    display: flex;
    gap: 3px;
    align-items: baseline;
    padding: 3px 8px;
    border-radius: 6px;
    text-align: left;
    font-size: 0.93em;
  }
  li button:hover {
    background: var(--bg-hover);
  }
  .prefix {
    width: 0.9em;
    flex: none;
    font-weight: 700;
    text-align: center;
  }
  .ava {
    flex: none;
    align-self: center;
    width: 20px;
    height: 20px;
    margin-right: 4px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: 0.72em;
    font-weight: 700;
    color: var(--nc);
    background: color-mix(in oklab, var(--nc) 20%, var(--bg));
  }
  .name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--fg);
  }
</style>
