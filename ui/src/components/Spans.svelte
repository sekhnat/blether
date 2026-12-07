<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { spanStyle } from '../lib/colors';
  import type { Span } from '../lib/types';

  let { spans }: { spans: Span[] } = $props();

  function open(e: MouseEvent, href: string) {
    e.preventDefault();
    openUrl(href).catch(() => {});
  }
</script>

{#each spans as span, i (i)}{@const st = spanStyle(span)}{#if span.href}<a
      href={span.href}
      class={st.cls}
      style={st.style}
      title={span.href}
      onclick={(e) => open(e, span.href!)}>{span.text}</a
    >{:else if st.cls || st.style}<span class={st.cls} style={st.style}>{span.text}</span>{:else}{span.text}{/if}{/each}
