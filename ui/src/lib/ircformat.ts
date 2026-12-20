// Formatting typed in the message box: the codes WeeChat's input line takes (user guide,
// "Colors": Ctrl+c then b, c, i, o, s, v or _), which the IRC plugin sends as they are while
// `irc.network.colors_send` is on. The box keeps the codes; `formatSpans` shows what they do.

import { ATTR, type Span } from './types';

export const CODES = {
  bold: '\x02',
  colour: '\x03',
  reset: '\x0F',
  reverse: '\x16',
  italic: '\x1D',
  strike: '\x1E',
  underline: '\x1F',
} as const;

/** The attributes that toggle: a code opens them and the same code closes them. */
export type Toggle = 'bold' | 'italic' | 'underline' | 'strike' | 'reverse';

/** IRC colours 00–15 as WeeChat names them (as `MIRC_COLORS` in weechat-model's color.rs). */
export const MIRC_COLORS = [
  'white',
  'black',
  'blue',
  'green',
  'lightred',
  'red',
  'magenta',
  'brown',
  'yellow',
  'lightgreen',
  'cyan',
  'lightcyan',
  'lightblue',
  'lightmagenta',
  'darkgray',
  'gray',
] as const;

const pad = (n: number) => String(n).padStart(2, '0');

/** A colour code. Two digits each, so that digits typed after it stay text. */
export function colourCode(fg: number, bg?: number | null): string {
  return `${CODES.colour}${pad(fg)}${bg == null ? '' : `,${pad(bg)}`}`;
}

/** The value with a format applied, and the selection to keep. */
export interface Formatted {
  value: string;
  start: number;
  end: number;
}

/**
 * Puts `open` and `close` around the selection (`start`–`end`), or, with no selection, at the
 * caret with the caret between them. A toggle around a selection already inside that toggle
 * takes it away again.
 */
export function wrap(value: string, start: number, end: number, open: string, close: string): Formatted {
  [start, end] = [Math.min(start, end), Math.max(start, end)];
  if (open === close && start < end && value.slice(start - open.length, start) === open && value.slice(end, end + close.length) === close) {
    return {
      value: value.slice(0, start - open.length) + value.slice(start, end) + value.slice(end + close.length),
      start: start - open.length,
      end: end - open.length,
    };
  }
  return {
    value: value.slice(0, start) + open + value.slice(start, end) + close + value.slice(end),
    start: start + open.length,
    end: end + open.length,
  };
}

/** A toggle (bold, italic…) on the selection or at the caret. */
export function toggle(value: string, start: number, end: number, what: Toggle): Formatted {
  return wrap(value, start, end, CODES[what], CODES[what]);
}

/** A colour on the selection or at the caret; `fg` null takes the colours back to default. */
export function colour(value: string, start: number, end: number, fg: number | null, bg?: number | null): Formatted {
  if (fg === null) return insert(value, start, end, CODES.colour);
  return wrap(value, start, end, colourCode(fg, bg), CODES.colour);
}

/** Ends every format: the reset code at the end of the selection, the caret after it. */
export function reset(value: string, start: number, end: number): Formatted {
  return insert(value, start, end, CODES.reset);
}

function insert(value: string, start: number, end: number, code: string): Formatted {
  const at = Math.max(start, end);
  return { value: value.slice(0, at) + code + value.slice(at), start: at + code.length, end: at + code.length };
}

/** What the format panel or a shortcut asks for. */
export type FormatAction = { kind: 'toggle'; what: Toggle } | { kind: 'colour'; fg: number | null; bg?: number } | { kind: 'reset' };

/** The action applied to the value and its selection. */
export function applyFormat(value: string, start: number, end: number, a: FormatAction): Formatted {
  if (a.kind === 'toggle') return toggle(value, start, end, a.what);
  if (a.kind === 'colour') return colour(value, start, end, a.fg, a.bg);
  return reset(value, start, end);
}

// The same codes as `color.rs` reads as mIRC fallbacks.
// biome-ignore lint/suspicious/noControlCharactersInRegex: IRC formatting codes are control characters
const ANY_CODE = /[\x02\x03\x0F\x16\x1D\x1E\x1F]/;

/** Whether the text has any formatting code. */
export function hasFormatting(text: string): boolean {
  return ANY_CODE.test(text);
}

/** The text without its codes (a colour's numbers included). */
export function stripFormatting(text: string): string {
  return formatSpans(text)
    .map((s) => s.text)
    .join('');
}

const TOGGLES: Record<string, number> = {
  [CODES.bold]: ATTR.BOLD,
  [CODES.italic]: ATTR.ITALIC,
  [CODES.underline]: ATTR.UNDERLINE,
  [CODES.reverse]: ATTR.REVERSE,
  [CODES.strike]: ATTR.STRIKE,
};

/** The spans the text shows as, read as `color.rs` reads mIRC codes. */
export function formatSpans(text: string): Span[] {
  const spans: Span[] = [];
  let fg: string | null = null;
  let bg: string | null = null;
  let attrs = 0;
  let run = '';
  const flush = () => {
    if (!run) return;
    const last = spans[spans.length - 1];
    if (last && (last.fg ?? null) === fg && (last.bg ?? null) === bg && (last.attrs ?? 0) === attrs) last.text += run;
    else spans.push({ text: run, fg, bg, attrs });
    run = '';
  };
  // One or two digits: a colour number (99 or one past 15: no colour).
  const digits = (i: number): [number | null, number] => {
    let j = i;
    while (j - i < 2 && j < text.length && text[j] >= '0' && text[j] <= '9') j++;
    return [j > i ? Number(text.slice(i, j)) : null, j];
  };
  const name = (n: number) => MIRC_COLORS[n] ?? null;
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c in TOGGLES) {
      flush();
      attrs ^= TOGGLES[c];
      i++;
    } else if (c === CODES.reset) {
      flush();
      [fg, bg, attrs] = [null, null, 0];
      i++;
    } else if (c === CODES.colour) {
      flush();
      const [f, j] = digits(i + 1);
      i = j;
      if (f === null) {
        [fg, bg] = [null, null];
        continue;
      }
      fg = name(f);
      if (text[i] === ',' && text[i + 1] >= '0' && text[i + 1] <= '9') {
        const [b, k] = digits(i + 1);
        i = k;
        bg = b === null ? bg : name(b);
      }
    } else {
      run += c;
      i++;
    }
  }
  flush();
  return spans;
}
