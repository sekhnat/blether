import { describe, expect, it } from 'vitest';
import { scopeText, wildcardMask } from './manage';

describe('manage', () => {
  it('turns WeeChat\'s regular expressions back into the masks typed', () => {
    expect(wildcardMask('^spam.*$')).toBe('spam*');
    expect(wildcardMask('^b@example\\.org$')).toBe('b@example.org');
    expect(wildcardMask('^bot[0-9]$')).toBeNull();
    expect(wildcardMask('^^bot$$')).toBeNull();
    expect(wildcardMask('bot')).toBeNull();
  });
  it('says where an ignore applies', () => {
    expect(scopeText('*', '*')).toBe('everywhere');
    expect(scopeText('libera', '*')).toBe('on libera');
    expect(scopeText('libera', '#rust')).toBe('in #rust on libera');
  });
});
