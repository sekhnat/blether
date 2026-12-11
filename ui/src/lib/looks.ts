// The themes ("looks") and what each one adds beyond its style sheet (ui/src/themes/<id>.css).
// Settings draws its theme cards and accent choices from this table, App.svelte sets the root
// attributes from it, and components check a look's traits instead of a theme name.

import type { Prefs, Tuning } from './types';

export type ThemeId =
  | 'system'
  | 'light'
  | 'dark'
  | 'cyber'
  | 'river'
  | 'constellation'
  | 'console'
  | 'threads'
  | 'riso'
  | 'abyss'
  | 'concrete'
  | 'ember';

export interface Accent {
  id: string;
  label: string;
  color: string;
}

export interface Look {
  id: ThemeId;
  name: string;
  /** What the look is drawn on; null follows the system (light or dark). */
  scheme: 'light' | 'dark' | null;
  /** The theme card in Settings. */
  swatch: { bg: string; accent: string; fg: string };
  /** Accent choices, the default first (`data-accent`). Cyber keeps its own setting. */
  accents: Accent[];
  /** The bar above the shell: Cyber's, Console's status line, Constellation's pulse bar, or
   *  the top bar every other theme draws in its own style. Shown per `tuningOf(prefs).bar`. */
  bar: 'cyber' | 'status' | 'pulse' | 'top';
  /** Fine-tuning defaults: px widths at 100% (null = the style sheet's own), whether the bar is
   *  on, and the texture overlay (null = the look has none). */
  defaults: { sidebar_w: number | null; nicklist_w: number | null; nick_col: number | null; bar: boolean; texture: boolean | null };
  /** A line above the buffer title naming its kind and server ("Channel // libera"). */
  kindLine: boolean;
  /** The mark after your nick in the composer and before the quick switch input. */
  prompt: string | null;
  /** The quick switch has a title row and key hints. */
  switcherChrome: boolean;
  /** The timeline always uses the IRC grid; "Cozy" only spaces its rows out. */
  ircGrid: boolean;
  /** Buffer numbers in the sidebar: 'alt' for 01–09 (Alt+1–9), 'all' for every buffer. */
  bufferNumbers: 'alt' | 'all' | null;
  /** The unread marker's text, given the lines after it; null keeps "New". */
  unreadLabel: ((n: number) => string) | null;
  /** Key hints under the composer. */
  hints: [key: string, label: string][] | null;
  /** The member list's header is a "Members" rule with the total. */
  nickHeader: boolean;
  /** Members show an initial before their nick. */
  nickAvatars: boolean;
  /** The buffer list is a table with a NO. / BUFFER / NEW head (Concrete). */
  bufferTable: boolean;
  /** Each buffer with unread lines shows a heat bar (River). */
  heat: boolean;
  /** A column of activity dots beside the timeline (Abyss). */
  gauge: boolean;
  /** The buffer's number and member and mention counts in the header (Concrete). */
  numberBlock: boolean;
  /** The last speakers' initials in the header (Ember). */
  faces: boolean;
}

const PLAIN = {
  accents: [],
  bar: 'top',
  defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: false, texture: null },
  kindLine: false,
  prompt: null,
  switcherChrome: false,
  ircGrid: false,
  bufferNumbers: null,
  unreadLabel: null,
  hints: null,
  nickHeader: false,
  nickAvatars: false,
  bufferTable: false,
  heat: false,
  gauge: false,
  numberBlock: false,
  faces: false,
} satisfies Partial<Look>;

export const LOOKS: Look[] = [
  { ...PLAIN, id: 'system', name: 'System', scheme: null, swatch: { bg: '#7d8090', accent: '#8b7cff', fg: '#f5f5f8' } },
  { ...PLAIN, id: 'light', name: 'Light', scheme: 'light', swatch: { bg: '#ffffff', accent: '#6450f0', fg: '#1c1d26' } },
  { ...PLAIN, id: 'dark', name: 'Dark', scheme: 'dark', swatch: { bg: '#14151b', accent: '#8b7cff', fg: '#e7e8ef' } },
  {
    ...PLAIN,
    id: 'cyber',
    defaults: { sidebar_w: 264, nicklist_w: 232, nick_col: 124, bar: true, texture: true },
    kindLine: true,
    prompt: '›',
    switcherChrome: true,
    name: 'Cyber',
    scheme: 'dark',
    swatch: { bg: '#07080b', accent: '#f3e600', fg: '#02d7f2' },
    bar: 'cyber',
    ircGrid: true,
    bufferNumbers: 'alt',
    unreadLabel: (n) => `▼ Unread · ${n}`,
    hints: [
      ['Tab', 'complete'],
      ['Shift+Enter', 'newline'],
      ['Alt+A', 'next activity'],
      ['/me', 'action'],
    ],
    nickHeader: true,
  },
  {
    ...PLAIN,
    id: 'river',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '›',
    switcherChrome: true,
    name: 'River',
    scheme: 'light',
    swatch: { bg: '#EEF1F4', accent: '#2F5BD3', fg: '#16202A' },
    accents: [
      { id: 'blue', label: 'Blue', color: '#2F5BD3' },
      { id: 'teal', label: 'Teal', color: '#0F766E' },
      { id: 'orange', label: 'Orange', color: '#AD4E0E' },
      { id: 'purple', label: 'Purple', color: '#6B3FA0' },
    ],
    unreadLabel: (n) => `New since you left · ${n}`,
    hints: [
      ['Tab', 'completes nicks and commands'],
      ['Shift Enter', 'for a new line'],
    ],
    nickAvatars: true,
    heat: true,
  },
  {
    ...PLAIN,
    id: 'constellation',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '✦',
    switcherChrome: true,
    name: 'Constellation',
    scheme: 'dark',
    swatch: { bg: '#0F1115', accent: '#F2A33A', fg: '#E7E9EE' },
    accents: [
      { id: 'amber', label: 'Amber', color: '#F2A33A' },
      { id: 'sky', label: 'Sky', color: '#7CC8F0' },
      { id: 'lilac', label: 'Lilac', color: '#B79CFF' },
      { id: 'mint', label: 'Mint', color: '#6FD49A' },
    ],
    bar: 'pulse',
  },
  {
    ...PLAIN,
    id: 'console',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '$',
    switcherChrome: true,
    name: 'Console',
    scheme: 'dark',
    swatch: { bg: '#121110', accent: '#FF8A3D', fg: '#E8E4DC' },
    accents: [
      { id: 'orange', label: 'Orange', color: '#FF8A3D' },
      { id: 'blue', label: 'Blue', color: '#8FB4FF' },
      { id: 'green', label: 'Green', color: '#C3E88D' },
      { id: 'coral', label: 'Coral', color: '#F07178' },
    ],
    bar: 'status',
    ircGrid: true,
    bufferNumbers: 'all',
    unreadLabel: (n) => `-- ${n} new --`,
    hints: [
      ['Alt 1–9', 'jump'],
      ['Alt A', 'next activity'],
      ['Ctrl K', 'palette'],
      ['PgUp', 'older lines'],
    ],
  },
  {
    ...PLAIN,
    id: 'threads',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '›',
    switcherChrome: true,
    name: 'Threads',
    scheme: 'light',
    swatch: { bg: '#F7F6F2', accent: '#0F6B63', fg: '#1B1D1C' },
    accents: [
      { id: 'teal', label: 'Teal', color: '#0F6B63' },
      { id: 'indigo', label: 'Indigo', color: '#3D55C4' },
      { id: 'rust', label: 'Rust', color: '#A8551E' },
      { id: 'violet', label: 'Violet', color: '#6A4AA8' },
    ],
    nickAvatars: true,
  },
  {
    ...PLAIN,
    id: 'riso',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '→',
    switcherChrome: true,
    name: 'Riso',
    scheme: 'light',
    swatch: { bg: '#F2EFE8', accent: '#FF4FA3', fg: '#1F3A93' },
    accents: [
      { id: 'pink', label: 'Pink', color: '#FF4FA3' },
      { id: 'orange', label: 'Orange', color: '#FF7A30' },
      { id: 'green', label: 'Green', color: '#00A95C' },
      { id: 'yellow', label: 'Yellow', color: '#FFD21F' },
    ],
    unreadLabel: (n) => `New · ${n}`,
  },
  {
    ...PLAIN,
    id: 'abyss',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '◦',
    switcherChrome: true,
    name: 'Abyss',
    scheme: 'dark',
    swatch: { bg: '#060A12', accent: '#4EE6D8', fg: '#CFD8E6' },
    accents: [
      { id: 'glow', label: 'Glow', color: '#4EE6D8' },
      { id: 'violet', label: 'Violet', color: '#A98BFF' },
      { id: 'lime', label: 'Lime', color: '#B6F27A' },
      { id: 'coral', label: 'Coral', color: '#FF8F7A' },
    ],
    nickAvatars: true,
    gauge: true,
  },
  {
    ...PLAIN,
    id: 'concrete',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '>',
    switcherChrome: true,
    name: 'Concrete',
    scheme: 'light',
    swatch: { bg: '#E6E4DF', accent: '#FF5A1F', fg: '#111111' },
    accents: [
      { id: 'signal', label: 'Signal', color: '#FF5A1F' },
      { id: 'yellow', label: 'Yellow', color: '#FFD400' },
      { id: 'green', label: 'Green', color: '#3DD6A3' },
      { id: 'blue', label: 'Blue', color: '#7FA7FF' },
    ],
    ircGrid: true,
    bufferNumbers: 'all',
    nickHeader: true,
    bufferTable: true,
    numberBlock: true,
  },
  {
    ...PLAIN,
    id: 'ember',
    defaults: { sidebar_w: null, nicklist_w: null, nick_col: null, bar: true, texture: false },
    kindLine: true,
    prompt: '~',
    switcherChrome: true,
    name: 'Ember',
    scheme: 'dark',
    swatch: { bg: '#14100D', accent: '#F0A04B', fg: '#EADBC8' },
    accents: [
      { id: 'ember', label: 'Ember', color: '#F0A04B' },
      { id: 'rose', label: 'Rose', color: '#E07A6A' },
      { id: 'olive', label: 'Olive', color: '#C9B458' },
      { id: 'sand', label: 'Sand', color: '#D9B98A' },
    ],
    faces: true,
  },
];

const BY_ID = new Map(LOOKS.map((l) => [l.id, l]));

/** The look for a theme value; an unknown value (a newer or older settings file) is System. */
export function look(id: string): Look {
  return BY_ID.get(id as ThemeId) ?? LOOKS[0];
}

/** The chosen accent of the current look, or its first; null when the look has no accent choice. */
export function accentOf(prefs: Pick<Prefs, 'theme' | 'theme_accents'>): string | null {
  const l = look(prefs.theme);
  if (!l.accents.length) return null;
  const chosen = prefs.theme_accents?.[l.id];
  return l.accents.some((a) => a.id === chosen) ? chosen! : l.accents[0].id;
}

/** A theme's fine-tuning, its stored values over the look's defaults. `bar` is whether a bar
 *  shows at all: a built-in window frame needs one for its buttons. */
export interface Tuned {
  text: Record<string, number>;
  sidebar_w: number | null;
  nicklist_w: number | null;
  nick_col: number | null;
  row_pad: number | null;
  time_gap: number | null;
  nick_gap: number | null;
  nick_left: boolean;
  texture: boolean;
  bar: boolean;
  frameless: boolean;
}

export function tuningOf(prefs: Pick<Prefs, 'theme' | 'theme_tuning'>): Tuned {
  const l = look(prefs.theme);
  const t: Tuning = prefs.theme_tuning?.[l.id] ?? {};
  const d = l.defaults;
  const frameless = t.frameless === true;
  return {
    text: t.text ?? {},
    sidebar_w: t.sidebar_w ?? d.sidebar_w,
    nicklist_w: t.nicklist_w ?? d.nicklist_w,
    nick_col: t.nick_col ?? d.nick_col,
    row_pad: t.row_pad ?? null,
    time_gap: t.time_gap ?? null,
    nick_gap: t.nick_gap ?? null,
    nick_left: t.nick_left ?? false,
    texture: d.texture !== null && (t.texture ?? d.texture),
    bar: frameless || (t.bar ?? d.bar),
    frameless,
  };
}
