<script lang="ts">
  // Previews for the links in one message (none when previews are off here).
  import { app } from '../lib/app.svelte';
  import { detectEmbeds, mentionsNsfw } from '../lib/embeds';
  import { plain } from '../lib/format';
  import type { BufferMeta, LineView } from '../lib/types';
  import EmbedItem from './EmbedItem.svelte';

  let { line, meta }: { line: LineView; meta: BufferMeta } = $props();

  const mode = $derived(app.previewMode(meta));
  const embeds = $derived.by(() => {
    if (mode === 'off') return [];
    const urls = line.message.filter((s) => s.href).map((s) => s.href!);
    return urls.length ? detectEmbeds(urls, { providers: app.prefs.media_providers, up1Servers: app.up1Servers }) : [];
  });
  const nsfw = $derived(app.prefs.media_nsfw_guard && mentionsNsfw(plain(line.message)));
</script>

{#each embeds as e (e.url)}
  <EmbedItem
    embed={e}
    lineId={line.id}
    buffer={meta.name}
    profileId={app.profileOf(meta.id)}
    auto={mode === 'auto' && !nsfw && (e.kind !== 'frame' || app.prefs.media_iframes_auto)}
  />
{/each}
