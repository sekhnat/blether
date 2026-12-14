// Connection and clock text shared by the themes' bars (TopBar, StatusLine, PulseBar).

import type { Status, Target } from './types';

/** How the relay is reached: wss, ws, ssh, local… */
export function transportOf(t: Target | undefined | null): string {
  if (!t) return '';
  if (t.type === 'remote') return /^(https|wss):/i.test(t.url) ? 'wss' : 'ws';
  if (t.type === 'managed') return 'local';
  return t.type;
}

const pad = (n: number) => String(n).padStart(2, '0');

/** "14:07", or "2:07 PM" with the 12-hour clock. */
export function clockText(now: Date, h24: boolean): string {
  const h = now.getHours();
  if (h24) return `${pad(h)}:${pad(now.getMinutes())}`;
  return `${h % 12 || 12}:${pad(now.getMinutes())} ${h < 12 ? 'AM' : 'PM'}`;
}

/** The connection state as one line. `short`: the lower-case form of the themes' bars.
 *  `connected`: what to say while connected (the bars show the transport, or nothing); the
 *  latency is added to it when known. A reason WeeChat gave (restarting, stopped) replaces the
 *  countdown. */
export function statusText(s: Status, opts: { short?: boolean; connected?: string } = {}): string {
  const short = !!opts.short;
  const secs = s.retry_in_ms ? Math.ceil(s.retry_in_ms / 1000) : null;
  if (s.reason && (s.state === 'connected' || s.state === 'reconnecting' || s.state === 'connecting')) {
    if (s.reason === 'restarting') return short ? 'weechat restarting…' : 'WeeChat is restarting…';
    const base = short ? 'weechat stopped' : 'WeeChat stopped';
    return secs ? `${base} · ${short ? 'retry' : 'retrying'} in ${secs}s` : `${base} · retrying…`;
  }
  switch (s.state) {
    case 'idle':
      return short ? 'offline' : 'Offline';
    case 'connecting':
      return short ? 'connecting…' : 'Connecting…';
    case 'connected': {
      const base = opts.connected ?? (short ? 'connected' : 'Connected');
      if (!base) return '';
      return s.latency_ms != null ? `${base} · ${s.latency_ms} ms` : base;
    }
    case 'reconnecting':
      if (secs) return short ? `retry in ${secs}s` : `Reconnecting in ${secs}s`;
      return short ? 'reconnecting…' : 'Reconnecting…';
    case 'failed':
      return short ? 'failed' : 'Connection failed';
  }
}

/** Several connections at a glance: the state their dot shows (the worst one's), and a line
 *  such as "2 connected · 1 failed". */
export function connectionsSummary(statuses: Status[]): { state: Status['state']; text: string } {
  const count = (st: Status['state'][]) => statuses.filter((s) => st.includes(s.state)).length;
  const connected = count(['connected']);
  const onTheWay = count(['connecting', 'reconnecting']);
  const failed = count(['failed']);
  const parts = [connected && `${connected} connected`, onTheWay && `${onTheWay} connecting`, failed && `${failed} failed`].filter(Boolean);
  const state: Status['state'] = failed ? 'failed' : onTheWay ? 'reconnecting' : connected ? 'connected' : 'idle';
  return { state, text: parts.join(' · ') || 'Offline' };
}
