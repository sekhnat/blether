<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount, tick, untrack } from 'svelte';
  import BufferView from './components/BufferView.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import PasteSheet from './components/PasteSheet.svelte';
  import MentionsView from './components/MentionsView.svelte';
  import IrcSetupDialog from './components/IrcSetupDialog.svelte';
  import JoinDialog from './components/JoinDialog.svelte';
  import ChannelDialog from './components/ChannelDialog.svelte';
  import ContextMenu from './components/ContextMenu.svelte';
  import ConnectScreen from './components/ConnectScreen.svelte';
  import SshPromptDialog from './components/SshPromptDialog.svelte';
  import SecurePromptDialog from './components/SecurePromptDialog.svelte';
  import CloseAskDialog from './components/CloseAskDialog.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import Switcher from './components/Switcher.svelte';
  import PulseBar from './components/PulseBar.svelte';
  import StatusLine from './components/StatusLine.svelte';
  import { hex, isLight, topColor } from './lib/bars';
  import TopBar from './components/TopBar.svelte';
  import { app } from './lib/app.svelte';
  import { importantUnread } from './lib/format';
  import { factor, sizeVars } from './lib/sizes';
  import { accentOf } from './lib/looks';
  import { loadLook } from './themes/looks';
  import { layout } from './lib/layout.svelte';
  import { ANDROID } from './lib/platform';
  import { classifySwipe, swipeBlocked } from './lib/swipe';

  let initError = $state<string | null>(null);

  onMount(() => {
    app.init().catch((e) => (initError = String(e)));
  });

  // Self-update (src-tauri/src/updates.rs): once a newer version is installed, offer
  // to restart into it.
  let updateReady = $state<string | null>(null);
  let updateError = $state<string | null>(null);
  onMount(() => {
    if (ANDROID) return;
    const off = listen<string>('update-installed', (e) => (updateReady = e.payload));
    invoke<{ installed: string | null }>('update_status')
      .then((s) => (updateReady ??= s.installed))
      .catch(() => {});
    return () => void off.then((f) => f());
  });
  async function restartForUpdate() {
    updateError = null;
    try {
      await invoke('update_restart');
    } catch (e) {
      updateError = String(e);
    }
  }

  /** The text size: the setting, times Android's font size (1 on the desktop). */
  const fontScale = () => (app.prefs.font_scale || 1) * app.systemFontScale;

  // The theme's font stacks (app.css), before any user font is put in front of them.
  const rootStyle = getComputedStyle(document.documentElement);
  const STACKS = { ui: rootStyle.getPropertyValue('--font-ui').trim(), mono: rootStyle.getPropertyValue('--font-mono').trim() };
  const withFamily = (family: string, stack: string) => `"${family.replace(/["\\;{}]/g, '')}", ${stack}`;

  // Theme, text size and font preferences.
  $effect(() => {
    const p = app.prefs;
    const root = document.documentElement;
    for (const [prop, family, stack] of [
      ['--font-ui', p.font_family, STACKS.ui],
      ['--font-mono', p.mono_font_family, STACKS.mono],
    ] as const) {
      if (family?.trim()) root.style.setProperty(prop, withFamily(family.trim(), stack));
      else root.style.removeProperty(prop);
    }
    // Animations off when asked here, or by the system unless asked for here (app.css).
    if (p.motion === 'reduce' || p.motion === 'full') root.dataset.motion = p.motion;
    else delete root.dataset.motion;
    root.style.setProperty('--scale', String(fontScale()));
    document.body.classList.toggle('mono', p.monospace);
  });

  // Bumped each time a look is put on (below): what reads its colours follows.
  let lookApplied = $state(0);

  // The look: put on once its style sheet has loaded (themes/looks.ts), so that it never shows
  // half styled; the one before stays until then.
  $effect(() => {
    const p = app.prefs;
    const theme = p.theme;
    // The accent: Cyber's own setting, or the look's chosen one (lib/looks.ts).
    const accent = theme === 'cyber' ? p.cyber_accent : accentOf(p);
    // What the look is drawn on (absent for System, which follows the OS).
    const scheme = theme === 'system' ? null : app.look.scheme;
    const apply = () => {
      if (app.prefs.theme !== theme) return;
      const root = document.documentElement;
      if (theme === 'system') delete root.dataset.theme;
      else root.dataset.theme = theme;
      if (accent) root.dataset.accent = accent;
      else delete root.dataset.accent;
      if (scheme) root.dataset.scheme = scheme;
      else delete root.dataset.scheme;
      lookApplied++;
    };
    loadLook(theme).then(apply, (e) => console.warn(`theme ${theme}:`, e));
  });

  // Android: the status and navigation bars take the theme's background (lib/bars.ts), once
  // the theme's styles apply; again when the system's light or dark changes (System theme).
  let systemDark = $state(matchMedia('(prefers-color-scheme: dark)').matches);
  onMount(() => {
    const q = matchMedia('(prefers-color-scheme: dark)');
    const on = () => (systemDark = q.matches);
    q.addEventListener('change', on);
    return () => q.removeEventListener('change', on);
  });
  let barsSent = '';
  $effect(() => {
    if (!ANDROID) return;
    void [lookApplied, app.tuned.bar, showChat, systemDark];
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const c = topColor();
        if (!c) return;
        const color = hex(c);
        const light = isLight(c);
        if (`${color}${light}` === barsSent) return;
        barsSent = `${color}${light}`;
        invoke('system_bars', { color, light }).catch(() => {});
      }),
    );
  });

  // Split view (W3): the core hears when the other pane shows or hides (the window's width,
  // the Mentions view), so it counts as read only while on screen. (A closed buffer, or its
  // connection, ends it: app.svelte.ts.)
  let splitShown = false;
  $effect(() => {
    const shown = !!app.splitBuffer;
    if (shown === splitShown) return;
    splitShown = shown;
    untrack(() => app.notifyView());
  });

  // Sizes (lib/sizes.ts), from the theme's own tuning: the size factors, panel widths, nick
  // column, row spacing and dialog zoom as variables on <html>, replaced when the theme changes.
  let sizeProps: string[] = [];
  $effect(() => {
    const p = app.prefs;
    const t = app.tuned;
    const root = document.documentElement;
    for (const name of sizeProps) root.style.removeProperty(name);
    const nickCol = t.nick_col ?? 124;
    const vars: Record<string, string> = {
      ...sizeVars(t.text, fontScale()),
      // Panels grow with their text too, but never take more than about half the window.
      '--sidebar-w': `min(calc(${t.sidebar_w != null ? `${t.sidebar_w}px` : 'var(--sidebar-w-base)'} * var(--k-sidebar, 1)), 45vw)`,
      '--nicklist-w': `min(calc(${t.nicklist_w != null ? `${t.nicklist_w}px` : 'var(--nicklist-w-base)'} * var(--k-members, 1)), 40vw)`,
      '--cy-nick-col': `${Math.round(nickCol * fontScale() * factor(t.text, 'messages') * factor(t.text, 'messages.nick'))}px`,
      '--dialog-zoom': String(factor(t.text, 'dialogs')),
    };
    if (t.nick_col != null) vars['--nick-col-track'] = `min(${vars['--cy-nick-col']}, 35%)`;
    if (t.row_pad != null) vars['--row-pad-user'] = `${t.row_pad}px`;
    if (t.time_gap != null) vars['--cy-time-gap'] = `${t.time_gap}px`;
    if (t.nick_gap != null) vars['--cy-nick-gap'] = `${t.nick_gap}px`;
    for (const [name, value] of Object.entries(vars)) root.style.setProperty(name, value);
    sizeProps = Object.keys(vars);
    if (t.row_pad != null) root.dataset.rowPad = '';
    else delete root.dataset.rowPad;
    if (t.time_gap != null) root.dataset.timeGap = '';
    else delete root.dataset.timeGap;
    if (t.nick_gap != null) root.dataset.nickGap = '';
    else delete root.dataset.nickGap;
    if (t.nick_left) root.dataset.nickLeft = '';
    else delete root.dataset.nickLeft;
    if (factor(t.text, 'dialogs') !== 1) root.dataset.dialogZoom = '';
    else delete root.dataset.dialogZoom;
  });

  // A built-in window frame (window buttons in the theme's bar) replaces the system title bar.
  $effect(() => {
    const decorated = !app.tuned.frameless;
    if (!app.attached) return;
    getCurrentWindow()
      .setDecorations(decorated)
      .catch(() => {});
  });

  // Custom CSS: the file's contents in the last <style> of the document, so it wins; updated
  // by the backend's watcher on every save.
  function setCustomCss(css: string | null) {
    let el = document.getElementById('custom-css');
    if (css === null) return el?.remove();
    if (!el) {
      el = document.createElement('style');
      el.id = 'custom-css';
    }
    el.textContent = css;
    document.head.appendChild(el);
  }
  $effect(() => {
    if (!app.attached || !app.prefs.custom_css) return;
    let stopped = false;
    let unlisten: (() => void) | undefined;
    listen<string | null>('custom-css', (e) => !stopped && setCustomCss(e.payload))
      .then((u) => {
        if (stopped) u();
        else unlisten = u;
        return invoke<{ disabled_by_env: boolean; css: string | null }>('custom_css');
      })
      .then((r) => !stopped && setCustomCss(r.css))
      .catch(() => {});
    return () => {
      stopped = true;
      unlisten?.();
      setCustomCss(null);
    };
  });

  // Dropped files upload (only while uploads are on: no listener otherwise).
  let dropping = $state(false);
  $effect(() => {
    if (!app.attached || !app.uploadsOn) return;
    let stop: (() => void) | undefined;
    let stopped = false;
    getCurrentWebview()
      .onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === 'enter' || p.type === 'over') dropping = showChat;
        else if (p.type === 'leave') dropping = false;
        else if (p.type === 'drop') {
          dropping = false;
          if (showChat && p.paths.length) app.uploadPath(p.paths[0]);
        }
      })
      .then((u) => (stopped ? u() : (stop = u)))
      .catch(() => {});
    return () => {
      stopped = true;
      stop?.();
      dropping = false;
    };
  });

  // The page's title: the buffer shown, after the unread count the window's title has (set by
  // the core, from the same counts), so that the two never disagree.
  $effect(() => {
    const b = app.buffer;
    const n = app.prefs.title_unread_count ? importantUnread(Object.values(app.hotlists)) : 0;
    document.title = `${n ? `(${n}) ` : ''}${b ? `${b.meta.label} — ` : ''}Blether`;
  });

  // A narrow window's drawer and member overlay close when another buffer is chosen, or the
  // Mentions view is opened (else it opens unseen behind the drawer).
  $effect(() => {
    void [app.current, app.view];
    untrack(() => layout.closePanels());
  });

  const showChat = $derived(app.connected && !app.connectOpen && app.store.order.length > 0);

  // Android's Back button closes what is on top, as Escape does with a keyboard. MainActivity
  // asks the page only while something is open (`set_back_wanted`); with nothing left to close,
  // it moves Blether to the background itself, still connected (as with Home).
  /** Menus and dialogs in the page (not all have state here): kept up to date by an observer. */
  let overlays = $state(0);
  const OVERLAYS = '[role=dialog], [role=alertdialog], [role=menu]';
  onMount(() => {
    if (!ANDROID) return;
    // From MainActivity (mobile.rs, `Native.backPressed`).
    (window as { __bletherBack?: () => void }).__bletherBack = () => void onBack();
    const count = () => (overlays = document.querySelectorAll(OVERLAYS).length);
    const observer = new MutationObserver(count);
    observer.observe(document.body, { childList: true, subtree: true });
    count();
    return () => observer.disconnect();
  });
  const backWanted = $derived(
    overlays > 0 ||
      app.switcherOpen ||
      app.settingsOpen ||
      app.sharesOpen ||
      app.searchOpen ||
      app.find !== null ||
      app.view === 'mentions' ||
      (app.connectOpen && app.connected) ||
      (layout.sidebarOpen && !layout.sidebarInline) ||
      (layout.nicklistOpen && !layout.nicklistInline),
  );
  $effect(() => {
    if (ANDROID) invoke('set_back_wanted', { wanted: backWanted }).catch(() => {});
  });
  // Android (setting `swipe_drawer`): a swipe right across the chat opens the buffer list, a
  // swipe left closes it. Decided when the finger lifts, so scrolling is untouched.
  let swipeStart: { x: number; y: number; t: number } | null = null;
  function onTouchStart(e: TouchEvent) {
    swipeStart = null;
    if (!ANDROID || !app.prefs.swipe_drawer || layout.sidebarInline || layout.nicklistOpen || e.touches.length !== 1) return;
    if (swipeBlocked(e.target)) return;
    const t = e.touches[0];
    swipeStart = { x: t.clientX, y: t.clientY, t: e.timeStamp };
  }
  function onTouchEnd(e: TouchEvent) {
    const s = swipeStart;
    swipeStart = null;
    const t = e.changedTouches[0];
    if (!s || !t) return;
    const swipe = classifySwipe(t.clientX - s.x, t.clientY - s.y, e.timeStamp - s.t);
    if (swipe === 'open' && !layout.sidebarOpen) layout.sidebarOpen = true;
    else if (swipe === 'close' && layout.sidebarOpen) layout.sidebarOpen = false;
  }

  /** What is open, to tell whether Back closed something. */
  const openState = () =>
    [
      document.querySelectorAll('[role=dialog], [role=alertdialog], [role=menu]').length,
      app.switcherOpen,
      app.settingsOpen,
      app.sharesOpen,
      app.searchOpen,
      app.find !== null,
      app.view,
      app.connectOpen,
      layout.sidebarOpen,
      layout.nicklistOpen,
    ].join();
  async function onBack() {
    const before = openState();
    // An open menu or dialog closes on Escape where it has the focus, the rest in onKey.
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    await tick();
    if (openState() !== before) return;
    if (app.find) app.closeFind();
    else if (app.searchOpen) app.searchOpen = false;
    else if (app.view === 'mentions') app.view = 'buffer';
    else if (app.connectOpen && app.connected) app.connectOpen = false;
    else await invoke('to_background').catch(() => {});
  }

  function onKey(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      if (showChat) app.switcherOpen = !app.switcherOpen;
    } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'f') {
      // Find in the buffer shown (W2).
      if (showChat && app.buffer) {
        e.preventDefault();
        app.openFind();
      }
    } else if (mod && e.key === ',') {
      e.preventDefault();
      app.settingsOpen = !app.settingsOpen;
    } else if (e.key === 'Escape') {
      if (app.switcherOpen) app.switcherOpen = false;
      else if (app.settingsOpen) app.settingsOpen = false;
      else if (app.sharesOpen) app.sharesOpen = false;
      else if (layout.closePanels()) e.preventDefault();
      else if (app.connectOpen && app.connected) app.connectOpen = false;
    } else if (showChat && e.altKey && !mod) {
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        app.selectRelative(-1);
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        app.selectRelative(1);
      } else if (e.key.toLowerCase() === 'a' || e.code === 'KeyA') {
        e.preventDefault();
        app.nextActivity();
      } else if (/^Digit[1-9]$/.test(e.code)) {
        e.preventDefault();
        const ids = app.navOrder();
        const id = ids[Number(e.code.slice(5)) - 1];
        if (id !== undefined) app.select(id);
      }
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if initError}
  <div class="fatal">
    <h1>Blether could not start</h1>
    <p>{initError}</p>
  </div>
{:else if !app.attached}
  <div class="boot"></div>
{:else if showChat}
  {#if app.tuned.bar}
    {#if app.look.bar === 'status'}<StatusLine />{:else if app.look.bar === 'pulse'}<PulseBar />{:else}<TopBar />{/if}
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions (the swipe is a shortcut; the drawer has its button) -->
  <div
    class="shell"
    class:drawer={!layout.sidebarInline}
    class:open={layout.sidebarOpen}
    class:under-bar={app.tuned.bar}
    ontouchstart={onTouchStart}
    ontouchend={onTouchEnd}
    ontouchcancel={() => (swipeStart = null)}
  >
    <Sidebar />
    {#if !layout.sidebarInline && layout.sidebarOpen}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="scrim" onclick={() => (layout.sidebarOpen = false)} data-sidebar-scrim></div>
    {/if}
    <main>
      {#if app.view === 'mentions'}
        <MentionsView />
      {:else if app.buffer && app.splitBuffer}
        <!-- Split view (W3): each pane stays on its side as the focus moves between them. -->
        {@const left = app.splitLeft ? app.buffer : app.splitBuffer}
        {@const right = app.splitLeft ? app.splitBuffer : app.buffer}
        <div class="split" data-split>
          {#key left.meta.id}
            <BufferView buffer={left} pane={app.splitLeft ? 'current' : 'beside'} />
          {/key}
          {#key right.meta.id}
            <BufferView buffer={right} pane={app.splitLeft ? 'beside' : 'current'} />
          {/key}
        </div>
      {:else if app.buffer}
        {#key app.buffer.meta.id}
          <BufferView buffer={app.buffer} />
        {/key}
      {:else}
        <div class="empty">Select a buffer</div>
      {/if}
    </main>
  </div>
{:else}
  <ConnectScreen />
{/if}

{#if app.switcherOpen && showChat}<Switcher />{/if}
{#if app.updateOffer && showChat}
  <!-- Android: a newer version found by the automatic check (Settings → About). -->
  <div class="update-offer" role="status" data-update-offer>
    <span>Blether {app.updateOffer.version} is out.</span>
    <button
      class="btn primary"
      data-update-offer-download
      onclick={() => {
        openUrl(app.updateOffer!.url).catch(() => {});
        app.dismissUpdate();
      }}>Download</button
    >
    <button class="icon-btn" aria-label="Not now" title="Not now" data-update-offer-dismiss onclick={() => app.dismissUpdate()}>×</button>
  </div>
{/if}
<!-- New messages and mentions, for screen readers (app.announce). -->
<div class="sr-only" aria-live="polite" data-live-region>{app.announcement}</div>
<!-- Loaded the first time Settings opens: most starts never open it. -->
{#if app.settingsOpen}{#await import('./components/SettingsDialog.svelte') then { default: SettingsDialog }}<SettingsDialog />{/await}{/if}
{#if app.sharesOpen}
  {#await import('./components/SharesDialog.svelte') then shares}<shares.default />{/await}
{/if}
{#if app.upload}
  {#await import('./components/UploadSheet.svelte') then sheet}<sheet.default />{/await}
{/if}
{#if dropping}<div class="drop-hint" data-drop-hint>Drop to upload</div>{/if}
{#if updateReady}
  <div class="update" role="status" data-update-ready>
    <span>Blether {updateReady} is installed.{#if updateError}<small>{updateError}</small>{/if}</span>
    <button class="btn primary" onclick={restartForUpdate}>Restart now</button>
    <button class="btn" onclick={() => (updateReady = null)}>Later</button>
  </div>
{/if}
{#if app.tuned.texture}<div class="texture" aria-hidden="true" data-texture></div>{/if}
{#if app.unpinAsk}
  {@const m = app.unpinAsk}
  <ConfirmDialog
    title="Also unpin in WeeChat?"
    message={`${m.label} is pinned in WeeChat too, by its "pinned" buffer variable (as Glowing Bear sets it). Remove that variable? If you keep it, the buffer stays pinned here.`}
    confirmLabel="Remove variable"
    onConfirm={() => {
      const id = m.id;
      app.unpinAsk = null;
      app.removeWeechatPin(id);
    }}
    onCancel={() => (app.unpinAsk = null)}
  />
{/if}
{#if app.menu}
  {@const menu = app.menu}
  {#key menu}
    <ContextMenu items={menu.items} x={menu.x} y={menu.y} label={menu.label} onClose={() => app.menu === menu && (app.menu = null)} />
  {/key}
{/if}
{#if app.ask}
  {@const ask = app.ask}
  <ConfirmDialog
    title={ask.title}
    message={ask.message}
    confirmLabel={ask.confirmLabel}
    danger={ask.danger}
    field={ask.field}
    onConfirm={(value) => {
      // Read before clearing: `ask` follows app.ask.
      const run = ask.onConfirm;
      app.ask = null;
      run(value);
    }}
    onCancel={() => (app.ask = null)}
  />
{/if}
{#if app.pasteAsk}<PasteSheet />{/if}
{#if app.ircSetup}<IrcSetupDialog />{/if}
{#if app.joinOpen}<JoinDialog />{/if}
{#if app.channelSettings}<ChannelDialog />{/if}
{#if app.closeAsk}<CloseAskDialog />{/if}
{#if app.sshPrompts.length}
  {@const prompt = app.sshPrompts[0]}
  {#key prompt.id}<SshPromptDialog {prompt} />{/key}
{:else if app.securePrompt}
  {@const prompt = app.securePrompt}
  {#key prompt.id}<SecurePromptDialog {prompt} />{/key}
{/if}

<style>
  /* One row exactly the window's height: every panel scrolls inside it, never the page. */
  .shell {
    position: relative;
    display: grid;
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    height: 100%;
    overflow: hidden;
  }
  /* Below the theme's bar: the top bar (TopBar.svelte, 34px at 100%), or the bar height the
     theme sets as --bar-h (Console's status line, Constellation's pulse bar). */
  .shell.under-bar {
    height: calc(100% - var(--bar-h, 34px * var(--k-topbar, 1)));
  }
  main {
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
  }
  /* Narrow window: the buffer list is a drawer over the chat. */
  .shell.drawer {
    grid-template-columns: minmax(0, 1fr);
  }
  .shell.drawer :global(.sidebar) {
    position: absolute;
    inset: 0 auto 0 0;
    z-index: 40;
    width: min(300px, 86vw);
    transform: translateX(-100%);
    visibility: hidden;
    transition:
      transform 180ms var(--ease),
      visibility 0s 180ms;
  }
  .shell.drawer.open :global(.sidebar) {
    transform: none;
    visibility: visible;
    box-shadow: var(--shadow);
    transition: transform 180ms var(--ease);
  }
  .scrim {
    position: absolute;
    inset: 0;
    z-index: 39;
    background: rgba(8, 8, 14, 0.4);
    animation: fade 120ms var(--ease);
  }
  .empty {
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--fg-faint);
  }
  .update {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 60;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: calc(100vw - 32px);
    padding: 10px 10px 10px 14px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius, 10px);
    background: var(--bg-elev);
    box-shadow: var(--shadow);
  }
  .update span {
    flex: 1;
  }
  .update small {
    display: block;
    color: var(--danger);
  }
  .drop-hint {
    position: fixed;
    inset: 12px;
    z-index: 70;
    display: grid;
    place-items: center;
    border: 2px dashed var(--accent);
    border-radius: 16px;
    background: color-mix(in oklab, var(--bg) 70%, transparent);
    color: var(--accent);
    font-size: 1.3em;
    font-weight: 650;
    pointer-events: none;
  }
  /* The theme's texture over everything (each theme's style sheet draws its own under
     :root[data-theme=…] .texture), never in the way of the pointer. */
  .texture {
    position: fixed;
    inset: 0;
    z-index: 100;
    pointer-events: none;
  }
  .split {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    height: 100%;
    min-height: 0;
  }
  .split > :global(.view + .view) {
    border-left: 1px solid var(--border);
  }
  .update-offer {
    position: fixed;
    z-index: 40;
    left: 50%;
    top: 12px;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(460px, calc(100vw - 24px));
    padding: 8px 8px 8px 14px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-elev);
    color: var(--fg);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.35);
  }
  .update-offer span {
    flex: 1;
  }
  .fatal {
    padding: 40px;
  }
  .fatal p {
    color: var(--danger);
    font-family: var(--font-mono);
  }
</style>
