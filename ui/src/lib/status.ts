// Connection and clock text shared by the themes' bars (TopBar, StatusLine, PulseBar).

import type { Target } from './types';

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
