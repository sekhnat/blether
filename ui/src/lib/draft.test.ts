import { describe, expect, it } from 'vitest';
import { adopt, changedKeys, copy, withEdits } from './draft';

type P = { theme: string; font_scale: number; theme_accents: Record<string, string> };

describe('a settings dialog copy', () => {
  const base: P = { theme: 'river', font_scale: 1, theme_accents: { river: '#00f' } };

  it('saves its own edits over the settings as they are now, not as they were', () => {
    const mine = { ...copy(base), theme: 'cyber' };
    // Changed elsewhere meanwhile (a shortcut changed the text size).
    const now = { ...base, font_scale: 1.2 };
    expect(withEdits(now, mine, base)).toEqual({ theme: 'cyber', font_scale: 1.2, theme_accents: { river: '#00f' } });
  });

  it('takes changes made elsewhere, except in the fields it edited itself', () => {
    const mine = { ...copy(base), theme: 'cyber' };
    const now = { ...base, theme: 'ember', font_scale: 1.2 };
    expect(adopt(mine, base, now)).toEqual({ theme: 'cyber', font_scale: 1.2, theme_accents: { river: '#00f' } });
  });

  it('never edits the settings in place: nested values are its own', () => {
    const settings = copy(base);
    const mine = copy(settings);
    mine.theme_accents.river = '#f00';
    expect(settings.theme_accents.river).toBe('#00f');
    expect(changedKeys(settings, mine)).toEqual(['theme_accents']);
    const saved = withEdits(settings, mine, settings);
    mine.theme_accents.river = '#0f0';
    expect(saved.theme_accents.river).toBe('#f00');
  });
});
