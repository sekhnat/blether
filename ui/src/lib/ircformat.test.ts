import { describe, expect, it } from 'vitest';
import { ATTR } from './types';
import { CODES, applyFormat, colour, colourCode, formatSpans, hasFormatting, reset, stripFormatting, toggle } from './ircformat';

const B = CODES.bold;
const C = CODES.colour;

describe('colourCode', () => {
  it('writes two digits, so digits typed after it stay text', () => {
    expect(colourCode(4)).toBe('\x0304');
    expect(colourCode(4, 1)).toBe('\x0304,01');
    expect(colourCode(12, 0)).toBe('\x0312,00');
  });
});

describe('toggle', () => {
  it('wraps the selection and keeps it selected', () => {
    expect(toggle('say hi now', 4, 6, 'bold')).toEqual({ value: `say ${B}hi${B} now`, start: 5, end: 7 });
  });
  it('takes the toggle away from a selection it already wraps', () => {
    expect(toggle(`say ${B}hi${B} now`, 5, 7, 'bold')).toEqual({ value: 'say hi now', start: 4, end: 6 });
  });
  it('puts the pair at the caret with the caret between', () => {
    expect(toggle('ab', 1, 1, 'italic')).toEqual({ value: `a${CODES.italic}${CODES.italic}b`, start: 2, end: 2 });
  });
  it('takes a selection made backwards', () => {
    expect(toggle('abc', 2, 0, 'underline').value).toBe(`${CODES.underline}ab${CODES.underline}c`);
  });
});

describe('colour', () => {
  it('wraps the selection in the colour and a bare colour code', () => {
    expect(colour('a red b', 2, 5, 4)).toEqual({ value: `a ${C}04red${C} b`, start: 5, end: 8 });
    expect(colour('x', 0, 1, 0, 1).value).toBe(`${C}00,01x${C}`);
  });
  it('without a colour, ends the colours at the caret', () => {
    expect(colour('ab', 1, 1, null)).toEqual({ value: `a${C}b`, start: 2, end: 2 });
  });
});

describe('reset', () => {
  it('goes after the selection', () => {
    expect(reset('abc', 0, 2)).toEqual({ value: `ab${CODES.reset}c`, start: 3, end: 3 });
  });
});

describe('formatSpans', () => {
  it('reads what color.rs reads (mirc_fallback_from_script_line)', () => {
    const spans = formatSpans(`${B}bold${B} ${C}04red${C} http://example.org`);
    expect(spans[0]).toEqual({ text: 'bold', fg: null, bg: null, attrs: ATTR.BOLD });
    expect(spans[2]).toEqual({ text: 'red', fg: 'lightred', bg: null, attrs: 0 });
    expect(spans[3].text).toBe(' http://example.org');
  });
  it('reads one or two digits, and a background after a comma', () => {
    expect(formatSpans(`${C}4,12x`)).toEqual([{ text: 'x', fg: 'lightred', bg: 'lightblue', attrs: 0 }]);
    expect(formatSpans(`${C}045`)).toEqual([{ text: '5', fg: 'lightred', bg: null, attrs: 0 }]);
    // A comma without a digit after it is text.
    expect(formatSpans(`${C}04,x`)).toEqual([{ text: ',x', fg: 'lightred', bg: null, attrs: 0 }]);
  });
  it('keeps the background when only the foreground changes, and a bare code clears both', () => {
    const spans = formatSpans(`${C}01,08a${C}04b${C}c`);
    expect(spans).toEqual([
      { text: 'a', fg: 'black', bg: 'yellow', attrs: 0 },
      { text: 'b', fg: 'lightred', bg: 'yellow', attrs: 0 },
      { text: 'c', fg: null, bg: null, attrs: 0 },
    ]);
  });
  it('treats 99 and unknown numbers as no colour', () => {
    expect(formatSpans(`${C}99x`)[0].fg).toBeNull();
    expect(formatSpans(`${C}42x`)[0].fg).toBeNull();
  });
  it('resets everything with ^O and stacks the toggles', () => {
    const spans = formatSpans(`${B}${CODES.italic}${CODES.underline}${CODES.strike}${CODES.reverse}a${CODES.reset}b`);
    expect(spans[0].attrs).toBe(ATTR.BOLD | ATTR.ITALIC | ATTR.UNDERLINE | ATTR.STRIKE | ATTR.REVERSE);
    expect(spans[1]).toEqual({ text: 'b', fg: null, bg: null, attrs: 0 });
  });
  it('joins runs of one style and keeps characters outside the BMP', () => {
    expect(formatSpans(`a${B}${B}b 😀`)).toEqual([{ text: 'ab 😀', fg: null, bg: null, attrs: 0 }]);
  });
});

describe('hasFormatting and stripFormatting', () => {
  it('tell plain text from formatted text', () => {
    expect(hasFormatting('plain')).toBe(false);
    expect(hasFormatting(`a${C}04b`)).toBe(true);
    expect(stripFormatting(`${B}a${B} ${C}04,01b${CODES.reset}`)).toBe('a b');
  });
});

describe('applyFormat', () => {
  it('applies each kind of action', () => {
    expect(applyFormat('ab', 0, 1, { kind: 'toggle', what: 'strike' }).value).toBe(`${CODES.strike}a${CODES.strike}b`);
    expect(applyFormat('ab', 0, 1, { kind: 'colour', fg: 99, bg: 4 }).value).toBe(`${C}99,04a${C}b`);
    expect(applyFormat('ab', 1, 1, { kind: 'reset' }).value).toBe(`a${CODES.reset}b`);
  });
  it('gives a background on its own over the default text colour', () => {
    expect(formatSpans(`${C}99,04a`)).toEqual([{ text: 'a', fg: null, bg: 'lightred', attrs: 0 }]);
  });
});
