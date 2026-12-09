import { describe, expect, it } from 'vitest';
import { accentOf, look, LOOKS, type ThemeId } from './looks';

const IDS: ThemeId[] = ['system', 'light', 'dark', 'cyber', 'river', 'constellation', 'console', 'threads', 'riso', 'abyss', 'concrete', 'ember'];
const NEW: ThemeId[] = ['river', 'constellation', 'console', 'threads', 'riso', 'abyss', 'concrete', 'ember'];

describe('looks', () => {
  it('lists every theme once, in picker order', () => {
    expect(LOOKS.map((l) => l.id)).toEqual(IDS);
  });

  it('gives each new look four accents with distinct ids, and none to the others', () => {
    for (const l of LOOKS) {
      if (NEW.includes(l.id)) {
        expect(l.accents).toHaveLength(4);
        expect(new Set(l.accents.map((a) => a.id)).size).toBe(4);
        expect(l.accents[0].color.toLowerCase()).toBe(l.swatch.accent.toLowerCase());
      } else {
        expect(l.accents).toEqual([]);
      }
      expect(l.scheme === null).toBe(l.id === 'system');
    }
  });

  it('treats an unknown theme as System', () => {
    expect(look('nope').id).toBe('system');
  });

  it('picks the chosen accent, or the first when none or an unknown one is chosen', () => {
    expect(accentOf({ theme: 'river', theme_accents: {} })).toBe('blue');
    expect(accentOf({ theme: 'river', theme_accents: { river: 'teal' } })).toBe('teal');
    expect(accentOf({ theme: 'river', theme_accents: { river: 'pink', riso: 'green' } })).toBe('blue');
    expect(accentOf({ theme: 'riso', theme_accents: { river: 'teal', riso: 'green' } })).toBe('green');
    expect(accentOf({ theme: 'dark', theme_accents: { dark: 'x' } })).toBeNull();
    expect(accentOf({ theme: 'cyber', theme_accents: {} })).toBeNull();
  });

  it("keeps Cyber's behaviour: top bar, IRC grid, Alt numbers, unread count, hints and members header", () => {
    const c = look('cyber');
    expect(c.bar).toBe('cyber');
    expect(c.ircGrid).toBe(true);
    expect(c.bufferNumbers).toBe('alt');
    expect(c.unreadLabel?.(3)).toBe('▼ Unread · 3');
    expect(c.hints?.map(([k]) => k)).toEqual(['Tab', 'Shift+Enter', 'Alt+A', '/me']);
    expect(c.nickHeader).toBe(true);
  });

  it('adds nothing to System, Light and Dark', () => {
    for (const id of ['system', 'light', 'dark']) {
      const l = look(id);
      expect([l.bar, l.ircGrid, l.bufferNumbers, l.unreadLabel, l.hints, l.nickHeader, l.nickAvatars, l.bufferTable, l.heat, l.gauge, l.numberBlock, l.faces]).toEqual(
        [null, false, null, null, null, false, false, false, false, false, false, false],
      );
    }
  });
});
