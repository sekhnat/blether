<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { chooseOpenPath } from '../lib/dialogs';
  import { ANDROID, platformText } from '../lib/platform';
  import { layout } from '../lib/layout.svelte';
  import { applyCompletion, completedCommand, cpLen, pasteSheet } from '../lib/format';
  import { acceptCommand, commandQuery, dangerousCommand, mayAsk, typedCommand } from '../lib/commands';
  import { commandHelp } from '../lib/command-help.svelte';
  import type { BufferMeta, Completion } from '../lib/types';
  import Icon from './Icon.svelte';
  import EmojiPicker from './EmojiPicker.svelte';
  import FormatPanel from './FormatPanel.svelte';
  import Spans from './Spans.svelte';
  import { applyFormat, formatSpans, hasFormatting, type FormatAction, type Toggle } from '../lib/ircformat';
  import { acceptEmoji, emojiQuery, loadEmoji, matchEmoji, useEmoji, type Emoji } from '../lib/emoji';

  let { meta }: { meta: BufferMeta } = $props();

  let ta: HTMLTextAreaElement;
  let text = $state('');
  let sending = $state(false);
  let error = $state<string | null>(null);
  let historyIndex = -1;

  // Commands suggested while a /command's first word is typed: WeeChat's completion of it,
  // asked for after a short pause (an answer to an older word is dropped).
  let caret = $state(0);
  let suggestions = $state<string[]>([]);
  let suggestSel = $state(0);
  /** The selection was moved with the arrows: Enter takes it (else Enter sends). */
  let suggestMoved = false;
  /** Escape (or leaving the box) hides the list until the next edit. */
  let suggestHidden = $state(false);
  let suggestBox = $state<HTMLElement>();
  const trackCaret = () => {
    if (ta && document.activeElement === ta) caret = ta.selectionStart ?? text.length;
  };
  const query = $derived(commandQuery(text, caret));
  let suggestAsked = 0;
  $effect(() => {
    const q = query;
    const id = ++suggestAsked;
    if (q === null || app.current === null) {
      suggestions = [];
      return;
    }
    const t = setTimeout(async () => {
      try {
        const c = await app.complete(q, cpLen(q));
        if (id !== suggestAsked) return;
        suggestions = [...new Set(c.list.map((w) => completedCommand(q, c, w)))].slice(0, 50);
        suggestSel = 0;
        suggestMoved = false;
      } catch {
        if (id === suggestAsked) suggestions = [];
      }
    }, 120);
    return () => clearTimeout(t);
  });
  /** The suggestions for the word as typed now (the answer may be for a shorter one). */
  const shown = $derived.by(() => {
    if (query === null || suggestHidden) return [];
    const q = query.toLowerCase();
    const list = suggestions.filter((c) => c.toLowerCase().startsWith(q));
    return list.length === 1 && list[0].toLowerCase() === q ? [] : list;
  });
  // Emoji for a `:shortcode` being typed (in the same list, when no command is suggested).
  let emojiList = $state<Emoji[] | null>(null);
  const emojiWord = $derived(query === null ? emojiQuery(text, caret) : null);
  $effect(() => {
    // Not loaded (offline, a chunk missing): no suggestions, asked again at the next word.
    if (emojiWord !== null && !emojiList) loadEmoji().then((d) => (emojiList = d.emoji)).catch(() => {});
  });
  const emojiShown = $derived(emojiWord !== null && emojiList && !suggestHidden ? matchEmoji(emojiList, emojiWord, 8) : []);
  /** How many suggestions are shown: commands, or else emoji. */
  const suggestCount = $derived(shown.length || emojiShown.length);
  $effect(() => {
    if (suggestSel >= suggestCount) suggestSel = 0;
  });
  function acceptEmojiSuggestion(e: Emoji) {
    const r = acceptEmoji(text, caret, e.char);
    useEmoji(e.char);
    text = r.text;
    keepDraft();
    tick().then(() => {
      // Gone meanwhile (the buffer closed): nothing to focus.
      if (!ta) return;
      ta.focus();
      ta.setSelectionRange(r.cursor, r.cursor);
      caret = r.cursor;
      autosize();
    });
  }
  /** The emoji picker (desktop): an emoji goes in at the caret. */
  let pickerOpen = $state(false);
  function pickEmoji(char: string) {
    useEmoji(char);
    pickerOpen = false;
    const at = ta?.selectionStart ?? text.length;
    text = text.slice(0, at) + char + text.slice(at);
    keepDraft();
    tick().then(() => {
      // Gone meanwhile (the buffer closed): nothing to focus.
      if (!ta) return;
      ta.focus();
      ta.setSelectionRange(at + char.length, at + char.length);
      caret = at + char.length;
      autosize();
    });
  }
  /** Formatting (IRC buffers: the IRC plugin sends the codes, other buffers would show them). */
  const formats = $derived(meta.plugin === 'irc');
  let formatOpen = $state(false);
  /** A format on the selection, or at the caret; the selection is kept. */
  function format(a: FormatAction) {
    const r = applyFormat(text, ta.selectionStart ?? text.length, ta.selectionEnd ?? text.length, a);
    text = r.value;
    historyIndex = -1;
    keepDraft();
    tick().then(() => {
      // Gone meanwhile (the buffer closed): nothing to focus.
      if (!ta) return;
      ta.focus();
      ta.setSelectionRange(r.start, r.end);
      caret = r.end;
      autosize();
    });
  }
  /** Ctrl (Cmd) + B, I or U. */
  const SHORTCUTS: Record<string, Toggle> = { b: 'bold', i: 'italic', u: 'underline' };
  /** What the text looks like sent, while it has formatting codes (the box shows none). */
  const preview = $derived(formats && hasFormatting(text) ? formatSpans(text) : null);

  // WeeChat's help: for the suggestion selected, or for the command whose arguments are being
  // typed (Escape hides it, as the list, until the next edit).
  const help = $derived(shown.length ? commandHelp(shown[suggestSel] ?? null) : suggestHidden ? null : commandHelp(typedCommand(text, caret)));
  function moveSuggestion(by: number) {
    suggestMoved = true;
    suggestSel = (suggestSel + by + suggestCount) % suggestCount;
    tick().then(() => suggestBox?.querySelector('.sel')?.scrollIntoView({ block: 'nearest' }));
  }
  function acceptSuggestion(command: string) {
    const r = acceptCommand(text, command);
    text = r.text;
    suggestions = [];
    keepDraft();
    tick().then(() => {
      // Gone meanwhile (the buffer closed): nothing to focus.
      if (!ta) return;
      ta.focus();
      ta.setSelectionRange(r.cursor, r.cursor);
      caret = r.cursor;
      autosize();
    });
  }

  /** Active completion cycle (Tab pressed repeatedly). */
  let cycle = $state<{ c: Completion; index: number; base: string; cursor: number } | null>(null);

  // Each buffer keeps its own draft: loaded when the buffer is shown, saved when it is left
  // (the composer is recreated per buffer, or reused: both go through this effect's cleanup).
  // Drafts are kept by buffer full name, which survives WeeChat restarts.
  $effect(() => {
    const m = meta;
    untrack(() => {
      text = app.draft(m) ?? '';
      cycle = null;
      historyIndex = -1;
      error = null;
    });
    tick().then(() => {
      autosize();
      // On Android focusing raises the keyboard over half the screen: only when tapped. In a
      // split view, only the pane typed in takes the focus (the other one would become it).
      if (!ANDROID && meta.id === app.current) ta?.focus();
    });
    return () => {
      clearTimeout(draftTimer);
      app.setDraft(m, untrack(() => text));
    };
  });

  // Saved drafts arriving after the composer opened (startup): fill an empty one.
  $effect(() => {
    if (!app.draftsLoaded) return;
    untrack(() => {
      const saved = app.draft(meta);
      if (saved && !text) {
        text = saved;
        tick().then(autosize);
      }
    });
  });

  // While typing, the draft is kept too (so it survives quitting without leaving the buffer).
  let draftTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingDraft: (() => void) | null = null;
  function keepDraft() {
    clearTimeout(draftTimer);
    const [m, value] = [meta, text];
    pendingDraft = () => {
      pendingDraft = null;
      app.setDraft(m, value);
    };
    draftTimer = setTimeout(pendingDraft, 500);
  }
  // Leaving the screen, a draft still waiting is kept at once: Android may end Blether in
  // the background, or Quit end it from the notification.
  $effect(() => {
    const flush = () => {
      if (!document.hidden || !pendingDraft) return;
      clearTimeout(draftTimer);
      pendingDraft();
    };
    document.addEventListener('visibilitychange', flush);
    return () => document.removeEventListener('visibilitychange', flush);
  });

  // A theme, text size or font change (or a web font finishing loading) changes the line
  // height: fit the box again, or it scrolls by a pixel or two.
  $effect(() => {
    void [app.prefs.theme, app.prefs.font_scale, app.prefs.monospace, app.prefs.font_family, app.prefs.mono_font_family];
    tick().then(autosize);
  });
  $effect(() => {
    const fonts = document.fonts;
    fonts?.addEventListener('loadingdone', autosize);
    return () => fonts?.removeEventListener('loadingdone', autosize);
  });
  // A width change fits the box again: measured while it was narrow (the window being laid out
  // again, hidden in the tray or restored), the text or placeholder wrapped into many lines and
  // the box stayed that tall, empty, until the next keystroke.
  $effect(() => {
    if (!ta || typeof ResizeObserver === 'undefined') return;
    let width = ta.clientWidth;
    const observer = new ResizeObserver(() => {
      if (ta.clientWidth === width) return;
      width = ta.clientWidth;
      autosize();
    });
    observer.observe(ta);
    const shown = () => !document.hidden && autosize();
    document.addEventListener('visibilitychange', shown);
    return () => {
      observer.disconnect();
      document.removeEventListener('visibilitychange', shown);
    };
  });

  // Mentions requested from the timeline / nicklist (and upload links), for this buffer only;
  // the request is consumed so that no other composer repeats it.
  $effect(() => {
    const req = app.insertRequest;
    if (!req || req.bufferId !== meta.id) return;
    untrack(() => {
      app.insertRequest = null;
      if (req.command && text.trim() === '') {
        // A command from the quick switcher: it is the whole line, to complete and send.
        text = `${req.text} `;
        tick().then(() => {
          if (!ta) return;
          ta.focus();
          ta.setSelectionRange(text.length, text.length);
          autosize();
        });
        return;
      }
      const raw = req.raw || req.command;
      const pos = ta.selectionStart ?? text.length;
      const before = text.slice(0, pos);
      const insert = raw
        ? `${before && !/\s$/.test(before) ? ' ' : ''}${req.text} `
        : text.trim() === ''
          ? `${req.text}: `
          : `${req.text} `;
      text = !raw && text.trim() === '' ? insert : text.slice(0, pos) + insert + text.slice(pos);
      tick().then(() => {
        if (!ta) return;
        const caret = !raw && text.trim() === insert.trim() ? text.length : pos + insert.length;
        ta.focus();
        ta.setSelectionRange(caret, caret);
        autosize();
      });
    });
  });

  // Pasting a file uploads it (when uploads are on). Pasted text that would make the message
  // box send many messages asks first; other text pastes as usual.
  function onPaste(e: ClipboardEvent) {
    const file = e.clipboardData?.files?.[0];
    if (file) {
      if (!app.uploadsOn) return;
      e.preventDefault();
      app.uploadFile(file);
      return;
    }
    const pasted = e.clipboardData?.getData('text/plain')?.replace(/\r\n?/g, '\n');
    if (!pasted) return;
    if (guard(text.slice(0, ta.selectionStart), pasted, text.slice(ta.selectionEnd))) e.preventDefault();
  }

  /** Text that becomes more messages than `paste_confirm_lines` asks first (PasteSheet).
   *  `pasted` goes between `before` and `after`; Cancel leaves the whole text in the box. */
  function guard(before: string, pasted: string, after: string): boolean {
    const all = before + pasted + after;
    const ask = pasteSheet(
      all,
      {
        multiline: meta.input_multiline,
        confirmLines: app.prefs.paste_confirm_lines,
        uploadLines: app.prefs.paste_upload_lines,
        uploadsOn: app.uploadsOn,
      },
      pasted,
    );
    if (!ask) return false;
    const done = () => {
      app.pasteAsk = null;
      text = all;
      keepDraft();
    };
    app.pasteAsk = {
      ...ask,
      // The pasted part leaves the box; the link goes where it was (or is sent by itself,
      // with upload_auto_send). A cancelled upload puts the text back.
      upload: () => {
        app.pasteAsk = null;
        text = before + after;
        keepDraft();
        tick().then(() => {
          autosize();
          ta?.focus();
          ta?.setSelectionRange(before.length, before.length);
          app.uploadText(pasted, () => {
            // A cancelled upload puts the text back, unless the box changed since (typed in,
            // or sent).
            if (text !== before + after) return;
            text = all;
            keepDraft();
            tick().then(autosize);
          });
        });
      },
      send: () => {
        done();
        send({ pasted: true }).then(() => ta?.focus());
      },
      cancel: () => {
        done();
        const caret = before.length + pasted.length;
        tick().then(() => {
          autosize();
          ta?.focus();
          ta?.setSelectionRange(caret, caret);
        });
      },
    };
    return true;
  }

  async function attach() {
    const path = await chooseOpenPath('Upload a file');
    if (path) app.uploadPath(path);
  }

  function autosize() {
    // Not laid out (no width): any height measured now would be wrong.
    if (!ta || ta.clientWidth === 0) return;
    ta.style.height = 'auto';
    const max = parseFloat(getComputedStyle(ta).maxHeight) || 220;
    ta.style.height = `${Math.min(ta.scrollHeight, max)}px`;
    // No scrollbar until the text is taller than the box can grow (a fractional line height
    // would otherwise show one for a pixel of overflow).
    ta.style.overflowY = ta.scrollHeight > max + 1 ? 'auto' : 'hidden';
  }

  /** `pasted`: the paste sheet was answered; `dangerous`: running the command was confirmed. */
  async function send(opts: { pasted?: boolean; dangerous?: boolean } = {}) {
    const value = text;
    if (!value.trim() || sending) return;
    const danger = opts.dangerous ? null : dangerousCommand(value);
    if (danger) {
      app.ask = {
        title: `Run ${danger.command}?`,
        message: danger.message,
        confirmLabel: 'Run',
        danger: true,
        onConfirm: () => {
          // The text may have changed under the dialog: only what was asked about runs.
          if (text === value) send({ ...opts, dangerous: true }).then(() => ta?.focus());
        },
      };
      return;
    }
    if (!opts.pasted && guard('', value, '')) return;
    sending = true;
    error = null;
    // Emptied at once: what is typed while WeeChat answers is the next message, and the sent
    // line can show in the timeline before the answer comes.
    text = '';
    // The draft waiting to be kept is the sent text: never kept (leaving the screen would).
    clearTimeout(draftTimer);
    pendingDraft = null;
    historyIndex = -1;
    await tick();
    autosize();
    try {
      await app.send(value);
    } catch (e) {
      error = String(e);
      // Not sent: back in the box, unless something new was typed meanwhile.
      if (!text) {
        text = value;
        await tick();
        autosize();
      }
    } finally {
      sending = false;
    }
  }

  async function complete() {
    const cursor = ta.selectionStart ?? text.length;
    if (cycle && cycle.c.list.length > 1) {
      cycle.index = (cycle.index + 1) % cycle.c.list.length;
      const r = applyCompletion(cycle.base, cycle.cursor, cycle.c, cycle.c.list[cycle.index]);
      text = r.text;
      await tick();
      ta.setSelectionRange(r.cursor, r.cursor);
      return;
    }
    try {
      const c = await app.complete(text, cpLen(text.slice(0, cursor)));
      if (!c.list.length) return;
      const base = text;
      const r = applyCompletion(base, cursor, c, c.list[0]);
      text = r.text;
      cycle = c.list.length > 1 ? { c, index: 0, base, cursor } : null;
      await tick();
      ta.setSelectionRange(r.cursor, r.cursor);
    } catch (e) {
      error = String(e);
    }
  }

  function browseHistory(dir: -1 | 1): boolean {
    const h = app.sentLines(meta);
    if (!h.length) return false;
    if (historyIndex === -1 && dir === 1) return false;
    if (historyIndex === -1) historyIndex = h.length;
    historyIndex = Math.min(Math.max(historyIndex + dir, 0), h.length);
    text = historyIndex === h.length ? '' : h[historyIndex];
    if (historyIndex === h.length) historyIndex = -1;
    tick().then(() => {
      autosize();
      ta.setSelectionRange(text.length, text.length);
    });
    return true;
  }

  function onKey(e: KeyboardEvent) {
    const shortcut = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey ? SHORTCUTS[e.key.toLowerCase()] : undefined;
    if (shortcut && formats) {
      e.preventDefault();
      format({ kind: 'toggle', what: shortcut });
      return;
    }
    if (e.key === 'Escape' && formatOpen) {
      // The panel takes no focus: its Escape (and Android's Back) comes here.
      e.preventDefault();
      e.stopPropagation();
      formatOpen = false;
      return;
    }
    if (suggestCount && !e.ctrlKey && !e.altKey && !e.metaKey) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        moveSuggestion(e.key === 'ArrowDown' ? 1 : -1);
        return;
      }
      if ((e.key === 'Tab' && !e.shiftKey) || (e.key === 'Enter' && !e.shiftKey && !e.isComposing && suggestMoved)) {
        e.preventDefault();
        cycle = null;
        if (shown.length) acceptSuggestion(shown[suggestSel]);
        else acceptEmojiSuggestion(emojiShown[suggestSel]);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        suggestHidden = true;
        return;
      }
    }
    if (e.key === 'Escape' && help && !cycle) {
      e.preventDefault();
      e.stopPropagation();
      suggestHidden = true;
      return;
    }
    // Shift+Tab is left to the browser: focus goes back, out of the message box.
    if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      e.preventDefault();
      complete();
      return;
    }
    if (e.key !== 'Shift') cycle = e.key === 'Tab' ? cycle : null;
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    } else if (e.key === 'ArrowUp' && !e.shiftKey && !text.slice(0, ta.selectionStart).includes('\n')) {
      if (browseHistory(-1)) e.preventDefault();
    } else if (e.key === 'ArrowDown' && !e.shiftKey && !text.slice(ta.selectionEnd).includes('\n')) {
      if (browseHistory(1)) e.preventDefault();
    } else if (e.key === 'Escape') {
      cycle = null;
    }
  }

  /** WeeChat's own input line on this buffer (its terminal interface), when shown and not already here. */
  const weechatInput = $derived(app.prefs.show_weechat_input && meta.input?.trim() && meta.input.trim() !== text.trim() ? meta.input : '');
  function takeWeechatInput() {
    const add = meta.input;
    text = text.trim() ? `${text.replace(/\s+$/, '')} ${add}` : add;
    tick().then(() => {
      // Gone meanwhile (the buffer closed): nothing to focus.
      if (!ta) return;
      ta.focus();
      ta.setSelectionRange(text.length, text.length);
      autosize();
    });
  }

  /** Android's two rows (nick and tools above the text): on a phone, or any window too narrow to
   *  dock the buffer list; a tablet's wide window has the desktop's one row (A5). */
  const twoRows = $derived(ANDROID && !layout.sidebarInline);

  const placeholder = $derived(
    meta.kind === 'channel' || meta.kind === 'private' ? `Message ${meta.label}` : `Command for ${meta.label}  (e.g. /help)`,
  );
</script>

{#snippet extras()}
  {#if formats}
    <button
      class="attach"
      class:on={formatOpen}
      onpointerdown={(e) => e.preventDefault()}
      onclick={() => (formatOpen = !formatOpen)}
      title="Formatting and colours"
      aria-label="Formatting and colours"
      aria-expanded={formatOpen}
      data-format
    >
      <Icon name="format" size={17} />
    </button>
  {/if}
  {#if ANDROID}
    <!-- No Tab key on a touch keyboard: complete the nick or command here (the keyboard stays). -->
    <button
      class="attach complete"
      onpointerdown={(e) => e.preventDefault()}
      onclick={() => void complete()}
      title="Complete nick or command"
      aria-label="Complete nick or command"
      data-complete
    >
      <Icon name="at" size={17} />
    </button>
  {/if}
  {#if !ANDROID}
    <button class="attach" onclick={() => (pickerOpen = !pickerOpen)} title="Emoji" aria-label="Emoji" aria-expanded={pickerOpen} data-emoji-picker>
      <Icon name="smile" size={17} />
    </button>
  {/if}
  {#if app.uploadsOn}
    <button class="attach" onclick={attach} title="Upload a file" aria-label="Upload a file" data-attach>
      <Icon name="paperclip" size={17} />
    </button>
  {/if}
{/snippet}

{#snippet sendButton()}
  <button class="send" onclick={() => send()} disabled={!text.trim() || sending} title={platformText('Send (Enter)')} aria-label="Send">
    {#if app.cyber}<span class="send-label">Send</span><Icon name="arrowRight" size={15} stroke={2.2} />{:else}<Icon
        name="send"
        size={17}
      />{/if}
  </button>
{/snippet}

<div class="composer-wrap">
  {#if cycle}
    <div class="completions">
      {#each cycle.c.list.slice(0, 40) as word, i (word)}
        <span class:sel={i === cycle.index}>{word}</span>
      {/each}
      {#if cycle.c.list.length > 40}<span class="more">+{cycle.c.list.length - 40}</span>{/if}
    </div>
  {/if}
  {#if shown.length && !cycle}
    <div class="suggestions" role="listbox" aria-label="Commands" data-command-suggestions bind:this={suggestBox}>
      {#each shown as command, i (command)}
        {@const asks = dangerousCommand(command) ? 'asks first' : mayAsk(command) ? 'may ask first' : ''}
        <button
          type="button"
          role="option"
          aria-selected={i === suggestSel}
          class:sel={i === suggestSel}
          data-command={command}
          tabindex="-1"
          onpointerdown={(e) => e.preventDefault()}
          onclick={() => acceptSuggestion(command)}
        >
          <span class="name">{command}</span>
          {#if asks}<span class="asks" title="Blether asks before running it">{asks}</span>{/if}
        </button>
      {/each}
    </div>
  {/if}
  {#if emojiShown.length && !shown.length && !cycle}
    <div class="suggestions emoji" role="listbox" aria-label="Emoji" data-emoji-suggestions bind:this={suggestBox}>
      {#each emojiShown as e, i (e.char)}
        <button
          type="button"
          role="option"
          aria-selected={i === suggestSel}
          class:sel={i === suggestSel}
          data-emoji={e.char}
          tabindex="-1"
          onpointerdown={(ev) => ev.preventDefault()}
          onclick={() => acceptEmojiSuggestion(e)}
        >
          <span class="char">{e.char}</span>
          <span class="name">:{e.codes[0] ?? e.name.replaceAll(' ', '_')}:</span>
          <span class="asks">{e.name}</span>
        </button>
      {/each}
    </div>
  {/if}
  {#if formatOpen && formats}<FormatPanel onformat={format} onclose={() => (formatOpen = false)} />{/if}
  {#if pickerOpen}<EmojiPicker onpick={pickEmoji} onclose={() => (pickerOpen = false)} />{/if}
  {#if help && !cycle}
    <div class="command-help" data-command-help={help.name}>
      <div class="usage"><span class="name">/{help.name}</span>{#if help.args[0]}&nbsp;{help.args[0]}{/if}</div>
      {#each help.args.slice(1, 4) as line, i (i)}<div class="usage more">{line}</div>{/each}
      {#if help.args.length > 4}<div class="usage more">…</div>{/if}
      <div class="what">{help.description}</div>
    </div>
  {/if}
  {#if error}<div class="error">{error}</div>{/if}
  {#if weechatInput}
    <button class="weechat-input" data-weechat-input title="Copy into the message box" onclick={takeWeechatInput}>
      <span>WeeChat input:</span> {weechatInput}
    </button>
  {/if}
  {#if preview}
    <div class="format-preview" data-format-preview title="As it will be sent"><Spans spans={preview} /></div>
  {/if}
  <div class="frame">
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="composer"
      class:android={twoRows}
      onclick={(e) => {
        // On a phone the box has a row above the text: a tap on its empty part types.
        if (twoRows && e.target === e.currentTarget) ta.focus();
      }}
    >
      {#if meta.nick}<span class="me" title="Your nick">{meta.nick}{#if app.look.prompt}<span class="caret">&nbsp;{app.look.prompt}</span>{/if}</span>{/if}
      <textarea
        bind:this={ta}
        bind:value={text}
        rows="1"
        {placeholder}
        enterkeyhint={ANDROID ? 'send' : undefined}
        spellcheck="true"
        oninput={() => {
          autosize();
          historyIndex = -1;
          suggestHidden = false;
          trackCaret();
          keepDraft();
        }}
        onkeydown={onKey}
        onkeyup={trackCaret}
        onclick={trackCaret}
        onselect={trackCaret}
        onblur={() => (suggestHidden = true)}
        onpaste={onPaste}
      ></textarea>
      {#if twoRows}
        <!-- On a phone: the nick and @ and Attach on a row above, the text beside Send below. -->
        <div class="actions">
          <div class="extras">{@render extras()}</div>
          {@render sendButton()}
        </div>
      {:else}
        {@render extras()}
        {@render sendButton()}
      {/if}
    </div>
  </div>
  {#if app.look.hints && !ANDROID}
    <!-- Keys, so not on Android. -->
    <div class="hints" data-composer-hints>
      {#each app.look.hints as [key, label] (key)}<span><b>{key}</b> {label}</span>{/each}
    </div>
  {/if}
</div>

<style>
  .weechat-input {
    display: block;
    width: 100%;
    margin: 0 0 6px;
    padding: 4px 10px;
    border-radius: 8px;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 0.85em;
    color: var(--fg-muted);
    background: var(--bg-elev);
    border: 1px dashed var(--border);
  }
  .weechat-input span {
    color: var(--fg-faint);
  }
  .weechat-input:hover {
    color: var(--fg);
  }
  .composer-wrap {
    padding: 0 calc(16px * var(--k-composer, 1)) calc(14px * var(--k-composer, 1));
    position: relative;
  }
  .composer {
    display: flex;
    align-items: flex-end;
    gap: calc(8px * var(--k-composer, 1));
    padding: calc(6px * var(--k-composer, 1)) calc(6px * var(--k-composer, 1)) calc(6px * var(--k-composer, 1)) calc(12px * var(--k-composer, 1));
    border-radius: calc(14px * var(--k-composer, 1));
    border: 1px solid var(--border);
    background: var(--bg-input);
    transition: border-color 120ms, box-shadow 120ms;
  }
  /* Android: two rows. Above, the nick on the left and @ and Attach on the right; below, the
     text across the box beside Send, on one line with it. (Doubled classes: over the theme's
     own composer rules.) */
  .composer-wrap .composer.android {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas:
      'me tools'
      'input send';
    align-items: center;
    row-gap: calc(2px * var(--k-composer, 1));
  }
  .composer-wrap .composer.android .actions {
    display: contents;
  }
  .composer-wrap .composer.android .me {
    grid-area: me;
    justify-self: start;
    align-self: center;
  }
  .composer-wrap .composer.android .extras {
    grid-area: tools;
    display: flex;
    justify-self: end;
    gap: calc(4px * var(--k-composer, 1));
  }
  .composer-wrap .composer.android textarea {
    grid-area: input;
    align-self: end;
  }
  .composer-wrap .composer.android .send {
    grid-area: send;
    align-self: end;
    /* Under the last tool, however many tools there are. */
    justify-self: end;
  }
  .attach {
    display: grid;
    place-items: center;
    width: calc(34px * var(--k-composer, 1));
    height: calc(34px * var(--k-composer, 1));
    border-radius: calc(10px * var(--k-composer, 1));
    color: var(--fg-faint);
    flex: none;
  }
  .attach:hover,
  .attach.on {
    background: var(--bg-hover);
    color: var(--fg);
  }
  /* The message as it will look, while it has formatting codes (the box shows none). */
  .format-preview {
    margin: 0 0 6px;
    padding: 4px 10px;
    border-radius: 8px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 6.5em;
    overflow: auto;
    background: var(--bg-elev);
    border: 1px solid var(--border);
  }
  .composer:focus-within {
    border-color: color-mix(in oklab, var(--accent) 60%, var(--border));
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .me {
    align-self: center;
    font-size: calc(0.8em * var(--f-composer-prompt, 1));
    font-weight: 650;
    color: var(--fg-muted);
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    padding: calc(2px * var(--k-composer-prompt, 1)) calc(8px * var(--k-composer-prompt, 1));
    border-radius: calc(999px * var(--k-composer-prompt, 1));
    max-width: calc(140px * var(--k-composer-prompt, 1));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  textarea {
    flex: 1;
    resize: none;
    border: 0;
    outline: none;
    background: transparent;
    line-height: 1.45;
    padding: calc(6px * var(--k-composer-input, 1)) 0;
    max-height: calc(220px * var(--k-composer-input, 1));
    min-height: calc(22px * var(--k-composer-input, 1));
  }
  textarea::placeholder {
    color: var(--fg-faint);
  }
  .send {
    display: grid;
    place-items: center;
    width: calc(34px * var(--k-composer-send, 1));
    height: calc(34px * var(--k-composer-send, 1));
    border-radius: calc(10px * var(--k-composer-send, 1));
    background: var(--accent);
    color: var(--accent-fg);
    transition: opacity 120ms, transform 80ms;
  }
  .send:disabled {
    background: var(--bg-active);
    color: var(--fg-faint);
    cursor: default;
  }
  .send:not(:disabled):active {
    transform: scale(0.96);
  }
  /* Commands suggested as a /command is typed. */
  .suggestions {
    display: flex;
    flex-direction: column;
    padding: calc(4px * var(--k-composer-completion, 1));
    margin-bottom: calc(6px * var(--k-composer-completion, 1));
    border-radius: calc(10px * var(--k-composer-completion, 1));
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
    font-size: calc(0.9em * var(--f-composer-completion, 1));
    max-height: calc(13.5em * var(--k-composer-completion, 1));
    overflow: auto;
  }
  .suggestions button {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex: none;
    padding: calc(5px * var(--k-composer-completion, 1)) calc(10px * var(--k-composer-completion, 1));
    border-radius: calc(6px * var(--k-composer-completion, 1));
    text-align: left;
    color: var(--fg-muted);
  }
  .suggestions button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .suggestions .sel,
  .suggestions .sel:hover {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .suggestions .name {
    font-family: var(--font-mono, monospace);
  }
  .suggestions .asks {
    margin-left: auto;
    font-size: 0.82em;
    color: var(--danger);
  }
  .suggestions.emoji .char {
    font-size: 1.2em;
    width: 1.4em;
  }
  .suggestions.emoji .asks {
    color: var(--fg-faint);
  }
  .suggestions .sel .asks {
    color: inherit;
    opacity: 0.85;
  }
  .command-help {
    padding: calc(6px * var(--k-composer-completion, 1)) calc(10px * var(--k-composer-completion, 1));
    margin-bottom: calc(6px * var(--k-composer-completion, 1));
    border-radius: calc(10px * var(--k-composer-completion, 1));
    background: var(--bg-elev);
    border: 1px solid var(--border);
    font-size: calc(0.85em * var(--f-composer-completion, 1));
    color: var(--fg-muted);
  }
  .command-help .usage {
    font-family: var(--font-mono, monospace);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .command-help .usage.more {
    padding-left: 2ch;
  }
  .command-help .name {
    color: var(--fg);
    font-weight: 600;
  }
  .command-help .what {
    margin-top: 2px;
  }
  .completions {
    display: flex;
    flex-wrap: wrap;
    gap: calc(4px * var(--k-composer-completion, 1));
    padding: calc(8px * var(--k-composer-completion, 1));
    margin-bottom: calc(6px * var(--k-composer-completion, 1));
    border-radius: calc(10px * var(--k-composer-completion, 1));
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
    font-size: calc(0.88em * var(--f-composer-completion, 1));
    max-height: calc(120px * var(--k-composer-completion, 1));
    overflow: auto;
  }
  .completions span {
    padding: calc(2px * var(--k-composer-completion, 1)) calc(8px * var(--k-composer-completion, 1));
    border-radius: calc(6px * var(--k-composer-completion, 1));
    color: var(--fg-muted);
  }
  .completions .sel {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .completions .more {
    color: var(--fg-faint);
  }
  /* Key hints (themes with lib/looks.ts `hints`). */
  .hints {
    display: flex;
    flex-wrap: wrap;
    gap: calc(4px * var(--k-composer-hints, 1)) calc(18px * var(--k-composer-hints, 1));
    padding: calc(6px * var(--k-composer-hints, 1)) calc(6px * var(--k-composer-hints, 1)) 0;
    font-size: calc(0.78em * var(--f-composer-hints, 1));
    color: var(--fg-faint);
  }
  .hints b {
    font-weight: 600;
    color: var(--fg-muted);
  }
  .error {
    color: var(--danger);
    font-size: 0.85em;
    padding: 0 calc(4px * var(--k-composer, 1)) calc(6px * var(--k-composer, 1));
  }
</style>
