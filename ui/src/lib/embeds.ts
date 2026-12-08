// Media previews: which links in a message can be previewed, and how. Pure (unit-tested).
// Patterns follow Glowing Bear's plugins (src/js/plugins.js).
//
// Kinds: `image`/`audio`/`video` are fetched by Blether's media proxy (Rust) and shown from
// `blether-media:`; `text` (Gist, Pastebin) is fetched as plain text; `up1` is an Up1 link
// (share.riseup.net), downloaded and decrypted by Blether; `frame` is a third-party player.

export type EmbedKind = 'image' | 'audio' | 'video' | 'text' | 'up1' | 'frame';

export interface Embed {
  /** Provider id (settings switch). */
  provider: string;
  kind: EmbedKind;
  /** The link in the message. */
  url: string;
  /** What is fetched or framed. */
  src: string;
  /** Player size (frames). */
  width?: number;
  height?: number;
  /** Clicking the preview opens this in the browser (e.g. a video's thumbnail). */
  open?: string;
}

export interface Provider {
  id: string;
  label: string;
  /** Third-party player (iframe). */
  frame: boolean;
}

/** Providers in the order they are tried (specific sites before file extensions). */
export const PROVIDERS: Provider[] = [
  { id: 'up1', label: 'Encrypted uploads (share.riseup.net)', frame: false },
  { id: 'youtube', label: 'YouTube (thumbnail; plays in the browser)', frame: false },
  { id: 'spotify', label: 'Spotify', frame: true },
  { id: 'soundcloud', label: 'SoundCloud', frame: true },
  { id: 'mixcloud', label: 'Mixcloud', frame: true },
  { id: 'streamable', label: 'Streamable', frame: true },
  { id: 'tiktok', label: 'TikTok', frame: true },
  { id: 'asciinema', label: 'asciinema', frame: true },
  { id: 'googlemaps', label: 'Google Maps', frame: true },
  { id: 'giphy', label: 'Giphy', frame: false },
  { id: 'yr', label: 'yr.no meteograms', frame: false },
  { id: 'gist', label: 'GitHub Gists', frame: false },
  { id: 'pastebin', label: 'Pastebin', frame: false },
  { id: 'image', label: 'Images', frame: false },
  { id: 'audio', label: 'Audio', frame: false },
  { id: 'video', label: 'Video', frame: false },
];

/** Hosts the CSP allows in frames; must match `frame-src` in tauri.conf.json. */
export const FRAME_HOSTS = [
  'https://open.spotify.com',
  'https://w.soundcloud.com',
  'https://player-widget.mixcloud.com',
  'https://streamable.com',
  'https://www.tiktok.com',
  'https://asciinema.org',
  'https://www.google.com',
  'https://maps.google.com',
];

type Rule = (url: URL, raw: string) => Omit<Embed, 'provider' | 'url'> | null;

const frame = (src: string, width = 480, height = 270) => ({ kind: 'frame' as const, src, width, height });

// Not offered, as their players do not work inside Blether (checked 2026-12-08):
// - YouTube's player refuses pages without an HTTP Referer (error 153), which a tauri://
//   page cannot send: its thumbnail is shown instead, and opens the video in the browser.
// - Twitch's player allows only http(s)://localhost parents (frame-ancestors), not tauri://.
// - Dailymotion's player needs a player id registered with Dailymotion (403 otherwise).
// - AlloCiné's old player page loads but never plays.
const host = (u: URL, ...names: string[]) => names.includes(u.hostname.toLowerCase().replace(/^www\./, ''));

const RULES: Record<string, Rule> = {
  youtube: (u) => {
    let id: string | null = null;
    if (host(u, 'youtu.be')) id = u.pathname.slice(1).split('/')[0];
    else if (host(u, 'youtube.com', 'm.youtube.com', 'music.youtube.com')) {
      if (u.pathname === '/watch') id = u.searchParams.get('v');
      else id = /^\/(?:embed|v|shorts|live)\/([^/?#]+)/.exec(u.pathname)?.[1] ?? null;
    }
    if (!id || !/^[\w-]{11}$/.test(id)) return null;
    return { kind: 'image', src: `https://i.ytimg.com/vi/${id}/hqdefault.jpg`, open: u.toString() };
  },
  spotify: (u) => {
    if (!host(u, 'open.spotify.com', 'play.spotify.com')) return null;
    const m = /^\/(?:intl-[\w-]+\/)?(track|album|playlist|artist|episode|show)\/([A-Za-z0-9]{22})/.exec(u.pathname);
    if (!m) return null;
    return frame(`https://open.spotify.com/embed/${m[1]}/${m[2]}`, 480, m[1] === 'track' || m[1] === 'episode' ? 152 : 352);
  },
  soundcloud: (u, raw) =>
    host(u, 'soundcloud.com', 'm.soundcloud.com') && u.pathname.split('/').filter(Boolean).length >= 2
      ? frame(`https://w.soundcloud.com/player/?url=${encodeURIComponent(raw)}&auto_play=false&visual=false`, 480, 166)
      : null,
  mixcloud: (u) =>
    host(u, 'mixcloud.com', 'm.mixcloud.com') && u.pathname.split('/').filter(Boolean).length >= 2
      ? frame(`https://player-widget.mixcloud.com/?feed=${encodeURIComponent(u.pathname)}&hide_cover=1&mini=1`, 480, 60)
      : null,
  streamable: (u) => {
    const id = host(u, 'streamable.com') ? /^\/(?:[se]\/)?(\w+)\/?$/.exec(u.pathname)?.[1] : null;
    return id ? frame(`https://streamable.com/e/${id}`) : null;
  },
  tiktok: (u) => {
    const id = host(u, 'tiktok.com', 'm.tiktok.com') ? /^\/@[^/]+\/video\/(\d+)/.exec(u.pathname)?.[1] : null;
    return id ? frame(`https://www.tiktok.com/embed/v2/${id}`, 325, 578) : null;
  },
  asciinema: (u) => {
    const id = host(u, 'asciinema.org') ? /^\/a\/(\w+)\/?$/.exec(u.pathname)?.[1] : null;
    return id ? frame(`https://asciinema.org/a/${id}/iframe`, 480, 300) : null;
  },
  googlemaps: (u, raw) => {
    const maps = /^maps\.google\.[a-z.]+$/.test(u.hostname) || (/^(www\.)?google\.[a-z.]+$/.test(u.hostname) && u.pathname.startsWith('/maps'));
    if (!maps) return null;
    const e = new URL(raw);
    e.protocol = 'https:';
    e.hostname = 'www.google.com';
    e.searchParams.set('output', 'embed');
    return frame(e.toString(), 480, 360);
  },
  giphy: (u) => {
    const id = host(u, 'giphy.com') ? /^\/gifs\/(?:[\w-]*-)?([A-Za-z0-9]+)\/?$/.exec(u.pathname)?.[1] : null;
    return id ? { kind: 'image', src: `https://media.giphy.com/media/${id}/giphy.gif` } : null;
  },
  yr: (u) => {
    // https://www.yr.no/en/forecast/daily-table/2-2643743/United%20Kingdom/England/London
    const id = host(u, 'yr.no') ? /^\/[a-z]{2}\/[\w-]+\/[\w-]+\/(\d-\d+)/.exec(u.pathname)?.[1] : null;
    return id ? { kind: 'image', src: `https://www.yr.no/en/content/${id}/meteogram.svg` } : null;
  },
  gist: (u) => {
    const id = host(u, 'gist.github.com') ? /^\/(?:[\w-]+\/)?([0-9a-f]{5,})\/?$/i.exec(u.pathname)?.[1] : null;
    return id ? { kind: 'text', src: `gist:${id}` } : null;
  },
  pastebin: (u) => {
    const id = host(u, 'pastebin.com') ? /^\/(?:raw\/)?([A-Za-z0-9]{8})\/?$/.exec(u.pathname)?.[1] : null;
    return id ? { kind: 'text', src: `pastebin:${id}` } : null;
  },
  image: (u, raw) => {
    if (!/\.(bmp|gif|ico|jpe?g|png|svg|tiff?|webp|avif)$/i.test(u.pathname)) return null;
    let src = raw;
    if (/^(i\.)?imgur\.com$/i.test(u.hostname)) src = raw.replace(/^http:/i, 'https:');
    if (host(u, 'dropbox.com') && u.pathname.startsWith('/s')) {
      const d = new URL(raw);
      d.searchParams.set('dl', '1');
      src = d.toString();
    }
    return { kind: 'image', src };
  },
  audio: (u, raw) => (/\.(flac|m4a|mp3|oga|ogg|opus|wav|aac)$/i.test(u.pathname) ? { kind: 'audio', src: raw } : null),
  video: (u, raw) => {
    if (/^(i\.)?imgur\.com$/i.test(u.hostname) && /\.gifv$/i.test(u.pathname)) {
      return { kind: 'video', src: raw.replace(/^http:/i, 'https:').replace(/\.gifv(?=$|[?#])/i, '.mp4') };
    }
    return /\.(mp4|m4v|webm|ogv|mov|mkv)$/i.test(u.pathname) ? { kind: 'video', src: raw } : null;
  },
};

/** Base URLs of the Up1 servers whose links are previewed (normalized with a trailing `/`). */
const normalize = (base: string) => (base.endsWith('/') ? base : `${base}/`).toLowerCase();

function up1(raw: string, servers: string[]): Omit<Embed, 'provider' | 'url'> | null {
  const hash = raw.indexOf('#');
  if (hash < 0) return null;
  const seed = raw.slice(hash + 1);
  if (!/^[\w-]{16,}$/.test(seed)) return null;
  const base = normalize(raw.slice(0, hash));
  return servers.some((s) => normalize(s) === base) ? { kind: 'up1', src: raw } : null;
}

export const MAX_EMBEDS = 4;

/** The previews for a message's links, at most one per link and [`MAX_EMBEDS`] in all. */
export function detectEmbeds(urls: string[], opts: { providers?: Record<string, boolean>; up1Servers?: string[] } = {}): Embed[] {
  const on = (id: string) => opts.providers?.[id] !== false;
  const out: Embed[] = [];
  for (const raw of [...new Set(urls)]) {
    let u: URL;
    try {
      u = new URL(raw);
    } catch {
      continue;
    }
    if (u.protocol !== 'https:' && u.protocol !== 'http:') continue;
    for (const p of PROVIDERS) {
      if (!on(p.id)) continue;
      const hit = p.id === 'up1' ? up1(raw, opts.up1Servers ?? []) : RULES[p.id](u, raw);
      if (hit) {
        out.push({ provider: p.id, url: raw, ...hit });
        break;
      }
    }
    if (out.length >= MAX_EMBEDS) break;
  }
  return out;
}

/** Glowing Bear's NSFW guard: the message mentions "nsfw". */
export const mentionsNsfw = (text: string): boolean => /nsfw/i.test(text);
