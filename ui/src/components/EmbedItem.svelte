<script lang="ts">
  // One preview: a "Show" chip until opened (no request before), then the content with a
  // header to hide it again. Size changes are announced to the timeline (ANCHOR before,
  // REFLOW after) so the reading position does not move.
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { tick } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { PROVIDERS, type Embed } from '../lib/embeds';
  import { ANCHOR, REFLOW } from '../lib/format';
  import type { MediaPreview } from '../lib/types';
  import Icon from './Icon.svelte';

  let {
    embed,
    lineId,
    buffer,
    profileId,
    auto,
  }: { embed: Embed; lineId: number; buffer: string; profileId: string | null; auto: boolean } = $props();

  // Line ids are a buffer's own, in a connection.
  const key = $derived(`${profileId ?? ''}\n${buffer}\n${lineId}\n${embed.url}`);
  let el = $state<HTMLElement>();
  let shown = $state(false);
  let preview = $state<MediaPreview | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  /** Audio/video play from a blob: URL (WebKitGTK plays no custom schemes). */
  let blobUrl = $state<string | null>(null);
  /** Gone from the page: a file that comes after is let go at once. */
  let disposed = false;
  $effect(() => () => {
    disposed = true;
    if (blobUrl) URL.revokeObjectURL(blobUrl);
  });

  const label = $derived(PROVIDERS.find((p) => p.id === embed.provider)?.label ?? embed.provider);
  const host = $derived.by(() => {
    try {
      return new URL(embed.url).host;
    } catch {
      return '';
    }
  });
  const what = $derived(
    embed.kind === 'frame' ? 'player' : embed.kind === 'up1' ? 'file' : embed.kind === 'text' ? 'text' : embed.kind,
  );

  const announce = (name: string) => el?.dispatchEvent(new Event(name, { bubbles: true }));

  async function settle() {
    await tick();
    announce(REFLOW);
  }

  async function load() {
    if (embed.kind === 'frame' || preview || loading) return;
    loading = true;
    error = null;
    try {
      // The buffer's connection: previews turned on in this buffer alone count.
      const p = await invoke<MediaPreview>('media_preview', { profileId, buffer, kind: embed.kind, src: embed.src });
      if ((p.kind === 'audio' || p.kind === 'video') && p.src) {
        const bytes = await invoke<ArrayBuffer>('media_bytes', { profileId, buffer, src: p.src });
        if (disposed) return;
        blobUrl = URL.createObjectURL(new Blob([bytes], { type: p.mime }));
      }
      announce(ANCHOR);
      preview = p;
    } catch (e) {
      announce(ANCHOR);
      error = String(e);
    } finally {
      loading = false;
      settle();
    }
  }

  function setShown(on: boolean) {
    announce(ANCHOR);
    shown = on;
    app.embedShown.set(key, on);
    if (on) load();
    settle();
  }

  // Initial state: the user's choice this session, else automatic mode.
  $effect(() => {
    const k = key;
    const initial = app.embedShown.get(k) ?? auto;
    if (initial && !shown) {
      shown = true;
      load();
    }
  });

  const box = $derived.by(() => {
    if (embed.kind === 'frame') return { w: embed.width ?? 480, h: embed.height ?? 270 };
    if (preview?.width && preview?.height) {
      const scale = Math.min(1, 400 / preview.width, 300 / preview.height);
      return { w: Math.max(1, Math.round(preview.width * scale)), h: Math.max(1, Math.round(preview.height * scale)) };
    }
    return null;
  });
</script>

<div class="embed" bind:this={el} data-embed={embed.provider} data-embed-kind={embed.kind}>
  {#if !shown}
    <button class="chip" onclick={() => setShown(true)} data-embed-show title={embed.url}>
      <Icon name="image" size={13} />
      Show {what} · {host}
    </button>
  {:else}
    <div class="head">
      <span>{label} · {host}{#if preview?.name} · {preview.name}{/if}</span>
      <button class="hide" onclick={() => setShown(false)} data-embed-hide>Hide</button>
    </div>
    {#if embed.kind === 'frame'}
      <iframe
        src={embed.src}
        title="{label} player"
        width={box?.w}
        height={box?.h}
        style:aspect-ratio="{box?.w} / {box?.h}"
        sandbox="allow-scripts allow-same-origin allow-popups allow-presentation"
        referrerpolicy="no-referrer"
        loading="lazy"
        allow="fullscreen; encrypted-media; picture-in-picture"
        allowfullscreen
        onload={() => announce(REFLOW)}
      ></iframe>
    {:else if error}
      <p class="error" data-embed-error>Preview failed: {error}</p>
    {:else if !preview}
      <div class="placeholder">Loading…</div>
    {:else if preview.kind === 'image' && embed.open}
      <button class="open" title="Open in the browser: {embed.open}" onclick={() => openUrl(embed.open!).catch(() => {})} data-embed-open>
        <img
          src={preview.src}
          alt=""
          width={box?.w}
          height={box?.h}
          style:aspect-ratio={box ? `${box.w} / ${box.h}` : undefined}
          onload={() => announce(REFLOW)}
        />
        <span class="play" aria-hidden="true">▶</span>
      </button>
    {:else if preview.kind === 'image'}
      <img
        src={preview.src}
        alt=""
        width={box?.w}
        height={box?.h}
        style:aspect-ratio={box ? `${box.w} / ${box.h}` : undefined}
        onload={() => announce(REFLOW)}
      />
    {:else if preview.kind === 'audio'}
      <audio controls preload="metadata" src={blobUrl} onloadedmetadata={() => announce(REFLOW)}></audio>
    {:else if preview.kind === 'video'}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video controls preload="metadata" src={blobUrl} onloadedmetadata={() => announce(REFLOW)}></video>
    {:else}
      {#each preview.files as f (f.name)}
        <div class="file">
          <small>{f.name}</small>
          <pre>{f.text}{#if f.truncated}{'\n'}…{/if}</pre>
        </div>
      {/each}
    {/if}
  {/if}
</div>

<style>
  .embed {
    margin: calc(4px * var(--k-messages-media, 1)) 0 calc(2px * var(--k-messages-media, 1));
    max-width: 100%;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: calc(6px * var(--k-messages-media, 1));
    padding: calc(2px * var(--k-messages-media, 1)) calc(10px * var(--k-messages-media, 1));
    border-radius: calc(999px * var(--k-messages-media, 1));
    border: 1px solid var(--border);
    background: var(--bg-elev);
    color: var(--fg-muted);
    font-size: 0.82em;
  }
  .chip:hover {
    border-color: var(--border-strong);
    color: var(--fg);
  }
  .head {
    display: flex;
    gap: calc(10px * var(--k-messages-media, 1));
    align-items: center;
    font-size: 0.78em;
    color: var(--fg-faint);
    margin-bottom: calc(3px * var(--k-messages-media, 1));
  }
  .hide {
    color: var(--fg-muted);
    text-decoration: underline;
  }
  img,
  video,
  iframe {
    display: block;
    max-width: min(100%, calc(480px * var(--k-messages-media, 1)));
    height: auto;
    border-radius: calc(8px * var(--k-messages-media, 1));
    border: 0;
    background: var(--bg-elev-2);
  }
  img {
    max-height: calc(300px * var(--k-messages-media, 1));
    object-fit: contain;
  }
  video {
    width: calc(400px * var(--k-messages-media, 1));
    aspect-ratio: 16 / 9;
  }
  audio {
    width: min(100%, calc(360px * var(--k-messages-media, 1)));
  }
  .open {
    position: relative;
    display: block;
    padding: 0;
  }
  .play {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-size: 2.4em;
    color: #fff;
    text-shadow: 0 2px 12px rgba(0, 0, 0, 0.7);
  }
  .placeholder {
    width: calc(160px * var(--k-messages-media, 1));
    height: calc(40px * var(--k-messages-media, 1));
    display: grid;
    place-items: center;
    color: var(--fg-faint);
    font-size: 0.85em;
    border-radius: calc(8px * var(--k-messages-media, 1));
    background: var(--bg-elev-2);
  }
  .file small {
    color: var(--fg-faint);
  }
  pre {
    margin: calc(2px * var(--k-messages-media, 1)) 0 calc(6px * var(--k-messages-media, 1));
    padding: calc(8px * var(--k-messages-media, 1)) calc(10px * var(--k-messages-media, 1));
    max-height: calc(260px * var(--k-messages-media, 1));
    overflow: auto;
    border-radius: calc(8px * var(--k-messages-media, 1));
    background: var(--bg-elev-2);
    font-family: var(--font-mono);
    font-size: 0.85em;
    white-space: pre;
  }
  .error {
    margin: calc(2px * var(--k-messages-media, 1)) 0;
    font-size: 0.85em;
    color: var(--danger);
  }
</style>
