import { describe, expect, it } from 'vitest';
import { factor, REGIONS, sizeVars } from './sizes';

describe('sizes', () => {
  it('defaults every factor to 1', () => {
    const vars = sizeVars({}, 1);
    expect(Object.values(vars).every((v) => v === '1')).toBe(true);
    const count = REGIONS.reduce((n, r) => n + 2 * (1 + r.parts.length), 0);
    expect(Object.keys(vars)).toHaveLength(count);
  });

  it('multiplies text size, region and part', () => {
    const vars = sizeVars({ messages: 2, 'messages.nick': 1.5 }, 1.1);
    expect(vars['--k-messages']).toBe('2.2');
    expect(vars['--k-messages-nick']).toBe('3.3');
    expect(vars['--k-messages-time']).toBe('2.2');
    expect(vars['--k-sidebar-badges']).toBe('1.1');
    expect(vars['--f-messages']).toBe('2');
    expect(vars['--f-messages-nick']).toBe('1.5');
    expect(vars['--f-messages-time']).toBe('1');
  });

  it('ignores invalid values', () => {
    const text = { a: 0, b: -1, c: NaN };
    expect(factor(text, 'a')).toBe(1);
    expect(factor(text, 'b')).toBe(1);
    expect(factor(text, 'c')).toBe(1);
    expect(factor(undefined, 'x')).toBe(1);
  });
});
