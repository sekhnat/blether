import { describe, expect, it } from 'vitest';
import { CYBER_REGIONS, cyberVars, factor } from './cyberSizes';

describe('cyber sizes', () => {
  it('defaults every factor to 1', () => {
    const vars = cyberVars({ cyber_text: {}, font_scale: 1 });
    expect(Object.values(vars).every((v) => v === '1')).toBe(true);
    const count = CYBER_REGIONS.reduce((n, r) => n + 1 + r.parts.length, 0);
    expect(Object.keys(vars)).toHaveLength(count);
  });

  it('multiplies text size, region and part', () => {
    const vars = cyberVars({ cyber_text: { messages: 2, 'messages.nick': 1.5 }, font_scale: 1.1 });
    expect(vars['--k-messages']).toBe('2.2');
    expect(vars['--k-messages-nick']).toBe('3.3');
    expect(vars['--k-messages-time']).toBe('2.2');
    expect(vars['--k-sidebar-badges']).toBe('1.1');
  });

  it('ignores invalid values', () => {
    expect(factor({ cyber_text: { a: 0, b: -1, c: NaN } }, 'a')).toBe(1);
    expect(factor({ cyber_text: { a: 0, b: -1, c: NaN } }, 'b')).toBe(1);
    expect(factor({ cyber_text: { a: 0, b: -1, c: NaN } }, 'c')).toBe(1);
    expect(factor({ cyber_text: undefined as unknown as Record<string, number> }, 'x')).toBe(1);
  });
});
