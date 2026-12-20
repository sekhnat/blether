<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { lastLineOf } from '../lib/menus';
  import { layout } from '../lib/layout.svelte';
  import { platformText } from '../lib/platform';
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
    app.openQuery(buffer.meta, nick).catch(() => {});
  }

  /** A click opens a private chat (setting `nick_click_query`, IRC buffers, not with myself). */
  const clickQueries = $derived(app.prefs.nick_click_query && buffer.meta.plugin === 'irc' && !!buffer.meta.server);
  const isMe = (nick: string) => nick === buffer.meta.nick;

  function onClick(nick: string) {
    if (pressed) {
      pressed = false;
      return;
    }
    if (clickQueries && !isMe(nick)) query(nick);
    else app.insert(nick);
    layout.nicklistOpen = false;
  }

  function nickMenu(e: MouseEvent, nick: string) {
    app.openMenu(e, 'Member', app.nickMenuItems(buffer.meta, nick, lastLineOf(nick, buffer.lines)?.tags));
  }

  // A long press on a touch screen opens the menu (the tap itself opens the chat).
  let pressTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(pressTimer));
  let pressed = false;
  function onPressStart(e: PointerEvent, nick: string) {
    pressed = false;
    if (e.pointerType !== 'touch') return;
    pressTimer = setTimeout(() => {
      pressed = true;
      nickMenu(e, nick);
    }, 500);
  }
  const onPressEnd = () => clearTimeout(pressTimer);

  // A big channel: each section draws only the members near the view, with space for the
  // others above and below (members' rows are all as tall). Smaller ones draw everyone.
  const WINDOWED_FROM = 300;
  const OVERSCAN = 30;
  const windowed = $derived(total > WINDOWED_FROM);
  let scroller = $state<HTMLDivElement>();
  const lists: Record<string, HTMLUListElement | undefined> = {};
  /** The height of a member's row, measured once rows are drawn. */
  let pitch = $state(24);
  /** Per section, the members drawn: [from, to). */
  let ranges = $state<Record<string, [number, number]>>({});
  const keyOf = (s: { group?: { id: number } | null }) => String(s.group?.id ?? 0);

  function place() {
    const el = scroller;
    if (!windowed || !el) return;
    const rows = el.querySelectorAll<HTMLElement>('li[data-row]');
    for (let i = 1; i < rows.length; i++) {
      if (rows[i].parentElement !== rows[i - 1].parentElement) continue;
      const d = rows[i].offsetTop - rows[i - 1].offsetTop;
      if (d > 0 && d < 200) pitch = d;
      break;
    }
    const top = el.scrollTop;
    const bottom = top + el.clientHeight;
    const next: Record<string, [number, number]> = {};
    for (const sec of sections) {
      const list = lists[keyOf(sec)];
      if (!list) continue;
      const n = sec.nicks.length;
      const clamp = (v: number) => Math.max(0, Math.min(n, v));
      next[keyOf(sec)] = [clamp(Math.floor((top - list.offsetTop) / pitch) - OVERSCAN), clamp(Math.ceil((bottom - list.offsetTop) / pitch) + OVERSCAN)];
    }
    if (JSON.stringify(next) !== JSON.stringify(ranges)) ranges = next;
  }

  let placing = 0;
  const placeSoon = () => {
    cancelAnimationFrame(placing);
    placing = requestAnimationFrame(place);
  };
  $effect(() => () => cancelAnimationFrame(placing));
  // Placed again when the members, the filter or the size change.
  $effect(() => {
    void sections;
    void windowed;
    placeSoon();
  });
  $effect(() => {
    if (!scroller) return;
    const observer = new ResizeObserver(placeSoon);
    observer.observe(scroller);
    return () => observer.disconnect();
  });
  const rangeOf = (key: string, n: number): [number, number] => (windowed ? (ranges[key] ?? [0, Math.min(n, 2 * OVERSCAN)]) : [0, n]);
</script>

{#snippet member(n: (typeof sections)[number]['nicks'][number])}
  <li data-row>
    <button
      onclick={() => onClick(n.name)}
      ondblclick={() => {
        if (!clickQueries) query(n.name);
      }}
      oncontextmenu={(e) => nickMenu(e, n.name)}
      onpointerdown={(e) => onPressStart(e, n.name)}
      onpointerup={onPressEnd}
      onpointercancel={onPressEnd}
      onpointerleave={onPressEnd}
      data-nick={n.name}
      title={platformText(
        clickQueries && !isMe(n.name)
          ? 'Click to open a private chat · right-click to mention and more'
          : 'Click to mention · double-click to open a private chat · right-click for more',
      )}
    >
      <span class="prefix" style={n.prefix_color ? `color:${cssColor(n.prefix_color)}` : ''}>{app.cyber && !n.prefix.trim() ? '·' : n.prefix}</span>
      {#if app.look.nickAvatars}<span class="ava" style:--nc={avaColor(n.name, n.color)} aria-hidden="true" data-nick-avatar>{initial(n.name)}</span>{/if}
      <span class="name" style={n.color ? `color:${cssColor(n.color)}` : ''}>{n.name}</span>
      {#if app.isWatched(n.name)}<span class="watched" title="Watched" data-watched>★</span>{/if}
    </button>
  </li>
{/snippet}

<aside class="nicklist">
  <header>
    {#if app.look.nickHeader}
      <span>Members</span><span class="rule"></span><span class="total">{total}</span>
    {:else}
      <span>{total} {total === 1 ? 'member' : 'members'}</span>
    {/if}
  </header>
  {#if total > 12 || app.cyber}
    <input class="filter" placeholder="Filter" aria-label="Filter the members" bind:value={filter} />
  {/if}
  <div class="scroll" bind:this={scroller} onscroll={windowed ? placeSoon : undefined}>
    {#each sections as s (keyOf(s))}
      {#if s.nicks.length}
        {@const [from, to] = rangeOf(keyOf(s), s.nicks.length)}
        <h4>{s.title} <span>{s.nicks.length}</span></h4>
        <ul bind:this={lists[keyOf(s)]}>
          {#if from > 0}<li class="space" aria-hidden="true" style:height="{from * pitch}px"></li>{/if}
          {#each from > 0 || to < s.nicks.length ? s.nicks.slice(from, to) : s.nicks as n (n.id)}
            {@render member(n)}
          {/each}
          {#if to < s.nicks.length}<li class="space" aria-hidden="true" style:height="{(s.nicks.length - to) * pitch}px"></li>{/if}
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
    padding: calc(14px * var(--k-members-header, 1)) calc(14px * var(--k-members-header, 1)) calc(8px * var(--k-members-header, 1));
    font-size: calc(0.75em * var(--f-members-header, 1));
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .filter {
    margin: 0 calc(10px * var(--k-members-header, 1)) calc(8px * var(--k-members-header, 1));
    height: calc(28px * var(--k-members-header, 1));
    padding: 0 calc(10px * var(--k-members-header, 1));
    border-radius: calc(7px * var(--k-members-header, 1));
    border: 1px solid var(--border);
    background: var(--bg-input);
    outline: none;
    font-size: calc(0.88em * var(--f-members-header, 1));
  }
  .filter:focus {
    border-color: var(--accent);
  }
  .scroll {
    position: relative;
    overflow-y: auto;
    overscroll-behavior: contain;
    flex: 1;
    min-height: 0;
    padding: 0 calc(6px * var(--k-members, 1)) calc(12px * var(--k-members, 1));
  }
  h4 {
    margin: calc(10px * var(--k-members-sections, 1)) calc(8px * var(--k-members-sections, 1)) calc(4px * var(--k-members-sections, 1));
    font-size: calc(0.72em * var(--f-members-sections, 1));
    font-weight: 700;
    color: var(--fg-faint);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  h4 span {
    font-weight: 500;
    margin-left: calc(4px * var(--k-members-sections, 1));
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li.space {
    margin: 0;
    padding: 0;
    border: 0;
  }
  li button {
    width: 100%;
    display: flex;
    gap: calc(3px * var(--k-members-nicks, 1));
    align-items: baseline;
    padding: calc(3px * var(--k-members-nicks, 1)) calc(8px * var(--k-members-nicks, 1));
    border-radius: calc(6px * var(--k-members-nicks, 1));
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
    width: calc(20px * var(--k-members-nicks, 1));
    height: calc(20px * var(--k-members-nicks, 1));
    margin-right: calc(4px * var(--k-members-nicks, 1));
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
  .watched {
    flex: none;
    margin-left: auto;
    color: var(--accent);
    font-size: 0.85em;
  }
</style>
