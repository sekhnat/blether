// Mapping of WeeChat color tokens (from the Rust color parser) to CSS.

import { ATTR, type Span } from './types';

/** xterm 256-color palette (same values as WeeChat's gui_color_term256). */
export const PALETTE_256: string[] = (() => {
  const base = [
    '#000000', '#800000', '#008000', '#808000', '#000080', '#800080', '#008080', '#c0c0c0',
    '#808080', '#ff0000', '#00ff00', '#ffff00', '#0000ff', '#ff00ff', '#00ffff', '#ffffff',
  ];
  const steps = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
  const hex = (n: number) => n.toString(16).padStart(2, '0');
  const out = [...base];
  for (let r = 0; r < 6; r++)
    for (let g = 0; g < 6; g++)
      for (let b = 0; b < 6; b++) out.push(`#${hex(steps[r])}${hex(steps[g])}${hex(steps[b])}`);
  for (let i = 0; i < 24; i++) {
    const v = 8 + i * 10;
    out.push(`#${hex(v)}${hex(v)}${hex(v)}`);
  }
  return out;
})();

export const BASIC_COLORS = new Set([
  'default', 'black', 'darkgray', 'red', 'lightred', 'green', 'lightgreen', 'brown', 'yellow', 'blue',
  'lightblue', 'magenta', 'lightmagenta', 'cyan', 'lightcyan', 'gray', 'white',
]);

/** CSS value for a color token, or null for "inherit". Theme variables keep colors readable. */
export function cssColor(token: string | null | undefined): string | null {
  if (!token || token === 'default') return null;
  // An option role (`@chat_nick`): only a plain name may go into the CSS value.
  if (token.startsWith('@')) return /^@[a-z_]+$/.test(token) ? `var(--r-${token.slice(1)}, inherit)` : null;
  if (BASIC_COLORS.has(token)) return `var(--c-${token})`;
  const n = Number(token);
  if (Number.isInteger(n) && n >= 0 && n < 256) {
    // 0-15 follow the theme's basic colors; others are tuned for contrast by the theme.
    if (n < 16) return `var(--t-${n})`;
    return `color-mix(in oklab, ${PALETTE_256[n]} var(--x-mix, 100%), var(--x-toward, #000))`;
  }
  return null;
}

/** Inline style and class list for a span. */
export function spanStyle(span: Span): { cls: string; style: string } {
  const a = span.attrs ?? 0;
  const cls: string[] = [];
  if (a & ATTR.BOLD) cls.push('b');
  if (a & ATTR.ITALIC) cls.push('i');
  if (a & ATTR.UNDERLINE) cls.push('u');
  if (a & ATTR.STRIKE) cls.push('s');
  if (a & ATTR.DIM) cls.push('dim');
  if (a & ATTR.EMPHASIS) cls.push('em');
  let fg = cssColor(span.fg);
  let bg = cssColor(span.bg);
  if (a & ATTR.REVERSE) {
    [fg, bg] = [bg ?? 'var(--bg)', fg ?? 'var(--fg)'];
  }
  if (bg) cls.push('hasbg');
  const style = [fg ? `color:${fg}` : '', bg ? `background:${bg}` : ''].filter(Boolean).join(';');
  return { cls: cls.join(' '), style };
}

/** A stable fallback color for a nick without one (used for avatars). */
export function nickHue(nick: string): number {
  let h = 5381;
  for (const ch of nick.toLowerCase()) h = ((h << 5) + h + ch.charCodeAt(0)) >>> 0;
  return h % 360;
}
