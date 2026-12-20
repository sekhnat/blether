<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { app } from '../lib/app.svelte';
  import { spanStyle } from '../lib/colors';
  import { linkedChannel, openableUrl, mathSegments, swatchSegments } from '../lib/format';
  import type { Span } from '../lib/types';
  import MathFormula from './Math.svelte';

  /**
   * `context`: the buffer the text belongs to, for message text and topics. Without it
   * (prefixes, nicks) spans render plainly: no channel links, swatches or maths.
   */
  let { spans, context = null }: { spans: Span[]; context?: { id: number; plugin: string; server: string | null } | null } = $props();

  const segments = $derived(context && app.prefs.math ? mathSegments(spans) : [{ kind: 'spans' as const, spans }]);
  const swatches = $derived(!!context && app.prefs.colour_swatches);
  const ctx = $derived({ linkChannels: app.prefs.link_channels, plugin: context?.plugin ?? null, server: context?.server ?? null });

  function open(e: MouseEvent, href: string) {
    e.preventDefault();
    // The opener permission allows the same schemes (src-tauri/capabilities).
    const url = openableUrl(href);
    if (url) openUrl(url).catch(() => {});
  }

  function join(e: MouseEvent, channel: string) {
    e.preventDefault();
    // In the buffer's connection, not the one of the pane typed in.
    if (context?.server) app.openChannel(context.server, channel, app.profileOf(context.id));
  }
</script>

{#snippet text(t: string)}{#if swatches}{#each swatchSegments(t) as p, i (i)}{p.text}{#if p.colour}<span
          class="swatch"
          style:background={p.colour}
          aria-hidden="true"
        ></span>{/if}{/each}{:else}{t}{/if}{/snippet}

<!-- A colour value that also looks like a channel (#ff0000) gets its swatch after the link. -->
{#snippet after(t: string)}{#each swatchSegments(t).filter((p) => p.colour) as p, i (i)}<span
      class="swatch"
      style:background={p.colour}
      aria-hidden="true"
    ></span>{/each}{/snippet}

{#each segments as seg, si (si)}{#if seg.kind === 'math'}<MathFormula tex={seg.tex} display={seg.display} />{:else}{#each seg.spans as span, i (i)}{@const st =
        spanStyle(span)}{@const channel = linkedChannel(span, ctx)}{#if span.href}<a
          href={span.href}
          class={st.cls}
          style={st.style}
          title={span.href}
          onclick={(e) => open(e, span.href!)}>{span.text}</a
        >{:else if channel}<a
          href="#{channel}"
          class="channel {st.cls}"
          style={st.style}
          title="Open {channel}"
          data-channel={channel}
          onclick={(e) => join(e, channel)}>{span.text}</a
        >{#if swatches}{@render after(span.text)}{/if}{:else if st.cls || st.style}<span class={st.cls} style={st.style}>{@render text(span.text)}</span>{:else}{@render text(
          span.text,
        )}{/if}{/each}{/if}{/each}

<style>
  .swatch {
    display: inline-block;
    width: 0.8em;
    height: 0.8em;
    margin: 0 0.15em 0 0.25em;
    vertical-align: -0.05em;
    border-radius: 3px;
    border: 1px solid var(--border-strong);
  }
</style>
