import { describe, expect, it } from 'vitest';
import { accentOf, look, LOOKS, tuningOf, type ThemeId } from './looks';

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

  it('adds nothing to System, Light and Dark but an optional plain top bar', () => {
    for (const id of ['system', 'light', 'dark']) {
      const l = look(id);
      expect([l.bar, l.ircGrid, l.bufferNumbers, l.unreadLabel, l.hints, l.nickHeader, l.nickAvatars, l.bufferTable, l.heat, l.gauge, l.numberBlock, l.faces]).toEqual(
        ['top', false, null, null, null, false, false, false, false, false, false, false],
      );
      expect([l.kindLine, l.prompt, l.switcherChrome]).toEqual([false, null, false]);
      expect(l.defaults).toEqual({ sidebar_w: null, nicklist_w: null, nick_col: null, bar: false, texture: null });
    }
  });

  it('gives Cyber and the eight looks a bar, a texture, the kind line, a prompt and the quick switch chrome', () => {
    for (const id of ['cyber', ...NEW]) {
      const l = look(id);
      expect(l.defaults.bar).toBe(true);
      expect(l.defaults.texture).not.toBeNull();
      expect(l.kindLine && l.switcherChrome).toBe(true);
      expect(l.prompt).toMatch(/^\S$/);
    }
    expect(look('console').bar).toBe('status');
    expect(look('constellation').bar).toBe('pulse');
    expect(look('river').bar).toBe('top');
  });

  it("keeps Cyber's defaults: 264 / 232 px panels, a 124 px nick column, scanlines on", () => {
    const t = tuningOf({ theme: 'cyber', theme_tuning: {} });
    expect(t).toEqual({ text: {}, sidebar_w: 264, nicklist_w: 232, nick_col: 124, row_pad: null, time_gap: null, nick_gap: null, nick_left: false, texture: true, bar: true, frameless: false });
  });

  it("tunes each theme on its own: stored values over the theme's defaults", () => {
    const theme_tuning = { river: { text: { messages: 1.5 }, sidebar_w: 300, texture: true, bar: false }, dark: { row_pad: 4 } };
    expect(tuningOf({ theme: 'river', theme_tuning })).toEqual({
      text: { messages: 1.5 },
      sidebar_w: 300,
      nicklist_w: null,
      nick_col: null,
      row_pad: null,
      time_gap: null,
      nick_gap: null,
      nick_left: false,
      texture: true,
      bar: false,
      frameless: false,
    });
    expect(tuningOf({ theme: 'threads', theme_tuning }).text).toEqual({});
    expect(tuningOf({ theme: 'dark', theme_tuning })).toMatchObject({ row_pad: 4, bar: false, texture: false });
  });

  it('keeps the spaces around the nick and its alignment (Android) per theme', () => {
    const theme_tuning = { cyber: { time_gap: 2, nick_gap: 4, nick_left: true } };
    expect(tuningOf({ theme: 'cyber', theme_tuning })).toMatchObject({ time_gap: 2, nick_gap: 4, nick_left: true });
    expect(tuningOf({ theme: 'river', theme_tuning })).toMatchObject({ time_gap: null, nick_gap: null, nick_left: false });
  });

  it('shows the bar whenever the window frame is built in, and no texture where the look has none', () => {
    expect(tuningOf({ theme: 'river', theme_tuning: { river: { bar: false, frameless: true } } })).toMatchObject({ bar: true, frameless: true });
    expect(tuningOf({ theme: 'light', theme_tuning: { light: { frameless: true } } }).bar).toBe(true);
    expect(tuningOf({ theme: 'light', theme_tuning: { light: { texture: true } } }).texture).toBe(false);
  });
});
