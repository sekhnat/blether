// Emoji: the `:shortcode` being typed, matching, and the recently used ones. The list itself
// (emoji.json, from emojibase-data by ui/scripts/emoji.mjs) loads the first time it is needed.

export interface Emoji {
  char: string;
  name: string;
  /** Index in `groups`. */
  group: number;
  /** GitHub-style shortcodes (`smile`), the first being the usual one. */
  codes: string[];
  /** Keywords to find it by. */
  tags: string;
}

export interface EmojiData {
  groups: string[];
  emoji: Emoji[];
}

let loaded: Promise<EmojiData> | null = null;

/** The emoji, loaded once (a separate file of the build). */
export function loadEmoji(): Promise<EmojiData> {
  loaded ??= import('./emoji.json').then(
    (m) => {
      const raw = (m.default ?? m) as { groups: string[]; emoji: [string, string, number, string, string][] };
      return {
        groups: raw.groups,
        emoji: raw.emoji.map(([char, name, group, codes, tags]) => ({ char, name, group, codes: codes ? codes.split(' ') : [], tags })),
      };
    },
    // A failed load is tried again next time, not kept.
    (e) => {
      loaded = null;
      throw e;
    },
  );
  return loaded;
}

/** The shortcode being typed before the caret: `:smi` (two characters at least, at the start
 *  of a word) gives `smi`. */
export function emojiQuery(text: string, caret: number): string | null {
  const m = text.slice(0, caret).match(/(?:^|\s):([a-z0-9_+-]{2,})$/i);
  return m ? m[1].toLowerCase() : null;
}

/** Emoji for a query, best first: shortcodes starting with it, then containing it, then
 *  names and keywords with a word starting with it. */
export function matchEmoji(list: Emoji[], query: string, limit: number): Emoji[] {
  const q = query.toLowerCase().replace(/^:|:$/g, '');
  if (!q) return [];
  const words = (s: string) => s.toLowerCase().split(/[\s_-]+/);
  const rank = (e: Emoji): number => {
    if (e.codes.some((c) => c === q)) return 0;
    if (e.codes.some((c) => c.startsWith(q))) return 1;
    if (words(e.name).some((w) => w.startsWith(q))) return 2;
    if (e.codes.some((c) => c.includes(q))) return 3;
    if (words(e.tags).some((w) => w.startsWith(q))) return 4;
    return 9;
  };
  return list
    .map((e, i) => ({ e, r: rank(e), i }))
    .filter((x) => x.r < 9)
    .sort((a, b) => a.r - b.r || a.i - b.i)
    .slice(0, limit)
    .map((x) => x.e);
}

/** `text` with the `:shortcode` before the caret replaced by the emoji. */
export function acceptEmoji(text: string, caret: number, char: string): { text: string; cursor: number } {
  const before = text.slice(0, caret).replace(/:[a-z0-9_+-]*$/i, '');
  const head = before + char;
  return { text: head + text.slice(caret), cursor: head.length };
}

const RECENT_KEY = 'blether.recentEmoji';
const RECENT_MAX = 24;

/** The emoji used last, most recent first. */
export function recentEmoji(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x) => typeof x === 'string').slice(0, RECENT_MAX) : [];
  } catch {
    return [];
  }
}

export function useEmoji(char: string) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify([char, ...recentEmoji().filter((c) => c !== char)].slice(0, RECENT_MAX)));
  } catch {
    // Without storage, nothing is remembered.
  }
}
