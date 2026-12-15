// What the buffer, nick and message menus offer, and the WeeChat commands behind them
// (spec ergonomics-and-history G6). Pure: the components turn these into menu items.

import type { BufferMeta, LineView, Span } from './types';

export type NickAction =
  | 'mention'
  | 'query'
  | 'whois'
  | 'op'
  | 'deop'
  | 'voice'
  | 'devoice'
  | 'kick'
  | 'kickban'
  | 'ignore'
  | 'ignores'
  | 'watch'
  | 'unwatch';

/** `|` separates groups. */
export type NickMenuEntry = NickAction | '|';

const isIrc = (m: BufferMeta) => m.plugin === 'irc';

/** The nick menu in a buffer: IRC buffers get WeeChat's IRC commands, channels the operator
 *  ones too, and Blether's watch list (G17); elsewhere only a mention. */
export function nickMenu(m: BufferMeta, watched = false): NickMenuEntry[] {
  if (!isIrc(m)) return ['mention'];
  const items: NickMenuEntry[] = ['mention', 'query', 'whois', watched ? 'unwatch' : 'watch'];
  if (m.kind === 'channel') items.push('|', 'op', 'deop', 'voice', 'devoice', 'kick', 'kickban');
  items.push('|', 'ignore', 'ignores');
  return items;
}

export const NICK_LABELS: Record<NickAction, string> = {
  mention: 'Mention',
  query: 'Message',
  whois: 'Whois',
  op: 'Op',
  deop: 'Deop',
  voice: 'Voice',
  devoice: 'Devoice',
  kick: 'Kick…',
  kickban: 'Kick and ban…',
  ignore: 'Ignore…',
  ignores: 'Ignored people…',
  watch: 'Watch',
  unwatch: 'Stop watching',
};

/** Actions that ask first (with ConfirmDialog). */
export const ASKS: ReadonlySet<NickAction> = new Set(['kick', 'kickban', 'ignore']);

/** The WeeChat command for a nick action (`mention`, `watch` and `ignores`, which opens Settings → Ignores, have none). `reason`: kick reason;
 *  `mask`: what to ignore (see {@link ignoreMask}); `server`: where the ignore applies. */
export function ircCommand(action: NickAction, nick: string, opts: { reason?: string; mask?: string; server?: string | null } = {}): string | null {
  const reason = opts.reason?.trim();
  switch (action) {
    case 'mention':
    case 'watch':
    case 'unwatch':
    case 'ignores':
      return null;
    case 'query':
      return `/query ${nick}`;
    case 'kick':
    case 'kickban':
      return reason ? `/${action} ${nick} ${reason}` : `/${action} ${nick}`;
    case 'ignore':
      return `/ignore addreplace ${opts.mask ?? nick}${opts.server ? ` ${opts.server}` : ''}`;
    default:
      return `/${action} ${nick}`;
  }
}

/** What to ignore for a nick: `user@host` from a line's `host_…` tag (WeeChat matches an ignore
 *  against the nick or the host), else the nick itself. */
export function ignoreMask(nick: string, tags: readonly string[] = []): string {
  const host = tags.find((t) => t.startsWith('host_'))?.slice(5);
  return host && /^[^\s@]+@[^\s@]+$/.test(host) ? host : nick;
}

/** The latest line by a nick with a host tag (the nicklist knows no hosts). */
export function lastLineOf(nick: string, lines: readonly LineView[]): LineView | null {
  for (let i = lines.length - 1; i >= 0; i--) {
    if (lines[i].nick === nick && lines[i].tags.some((t) => t.startsWith('host_'))) return lines[i];
  }
  return null;
}

/** The composer text quoting a message: `nick: text`, at most 400 characters. */
export function quoteText(nick: string | null, text: string): string {
  const q = `${nick ? `${nick}: ` : ''}${text.replace(/\s+/g, ' ').trim()}`;
  const chars = Array.from(q);
  return chars.length > 400 ? chars.slice(0, 399).join('') + '…' : q;
}

/** The message's only link, if it has exactly one. */
export function onlyLink(spans: readonly Span[]): string | null {
  const links = [...new Set(spans.map((s) => s.href).filter((h): h is string => !!h))];
  return links.length === 1 ? links[0] : null;
}
