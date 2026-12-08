// Cyber theme sizes: one factor per region of the window and per part of a region, stored in
// prefs.cyber_text by `region` or `region.part` (absent = 1). The theme's style sheet sizes
// every length of a part as `calc(Npx * var(--k-<region>-<part>, 1))`, so text and the boxes
// around it grow together.

import type { Prefs } from './types';

export interface SizePart {
  key: string;
  label: string;
}
export interface SizeRegion extends SizePart {
  parts: SizePart[];
}

export const CYBER_REGIONS: SizeRegion[] = [
  {
    key: 'topbar',
    label: 'Top bar',
    parts: [
      { key: 'brand', label: 'Brand' },
      { key: 'status', label: 'Mentions and connection' },
      { key: 'clock', label: 'Clock' },
    ],
  },
  {
    key: 'sidebar',
    label: 'Buffer list',
    parts: [
      { key: 'jump', label: 'Jump / filter' },
      { key: 'labels', label: 'Section labels' },
      { key: 'names', label: 'Buffer names' },
      { key: 'marks', label: 'Glyphs and indexes' },
      { key: 'badges', label: 'Badges' },
    ],
  },
  {
    key: 'header',
    label: 'Buffer header',
    parts: [
      { key: 'kind', label: 'Kind line' },
      { key: 'title', label: 'Title' },
      { key: 'topic', label: 'Topic' },
      { key: 'buttons', label: 'Buttons' },
    ],
  },
  {
    key: 'messages',
    label: 'Messages',
    parts: [
      { key: 'time', label: 'Time' },
      { key: 'nick', label: 'Nick' },
      { key: 'text', label: 'Text' },
      { key: 'events', label: 'Joins and quits' },
      { key: 'markers', label: 'Day and unread markers' },
      { key: 'media', label: 'Media previews' },
    ],
  },
  {
    key: 'composer',
    label: 'Composer',
    parts: [
      { key: 'prompt', label: 'Prompt' },
      { key: 'input', label: 'Input' },
      { key: 'send', label: 'Send button' },
      { key: 'completion', label: 'Completion bar' },
      { key: 'hints', label: 'Hints' },
    ],
  },
  {
    key: 'members',
    label: 'Members',
    parts: [
      { key: 'header', label: 'Header and filter' },
      { key: 'sections', label: 'Section titles' },
      { key: 'nicks', label: 'Nicks' },
    ],
  },
  {
    key: 'switcher',
    label: 'Quick switch',
    parts: [
      { key: 'input', label: 'Input' },
      { key: 'results', label: 'Results' },
      { key: 'hints', label: 'Hints' },
    ],
  },
  { key: 'dialogs', label: 'Dialogs', parts: [] },
];

export const SIZE_MIN = 0.5;
export const SIZE_MAX = 3;

/** The factor stored for `key` (`region` or `region.part`), 1 when absent or invalid. */
export function factor(prefs: Pick<Prefs, 'cyber_text'>, key: string): number {
  const v = prefs.cyber_text?.[key];
  return typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : 1;
}

const round = (n: number) => String(Math.round(n * 10000) / 10000);

/** The CSS variables for every region and part: Text size × region × part. */
export function cyberVars(prefs: Pick<Prefs, 'cyber_text' | 'font_scale'>): Record<string, string> {
  const scale = prefs.font_scale > 0 ? prefs.font_scale : 1;
  const vars: Record<string, string> = {};
  for (const r of CYBER_REGIONS) {
    const k = scale * factor(prefs, r.key);
    vars[`--k-${r.key}`] = round(k);
    for (const p of r.parts) vars[`--k-${r.key}-${p.key}`] = round(k * factor(prefs, `${r.key}.${p.key}`));
  }
  return vars;
}
