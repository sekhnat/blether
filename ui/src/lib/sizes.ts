// Sizes: one factor per region of the window and per part of a region, stored per theme in
// prefs.theme_tuning[theme].text by `region` or `region.part` (absent = 1). The components and
// every theme's style sheet size each length of a part as `calc(Npx * var(--k-<region>-<part>, 1))`,
// so text and the boxes around it grow together.

export interface SizePart {
  key: string;
  label: string;
}
export interface SizeRegion extends SizePart {
  parts: SizePart[];
}

export const REGIONS: SizeRegion[] = [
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
export function factor(text: Record<string, number> | undefined, key: string): number {
  const v = text?.[key];
  return typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : 1;
}

const round = (n: number) => String(Math.round(n * 10000) / 10000);

/** The CSS variables for every region and part: `--k-*` is Text size × region × part (for px
 *  lengths); `--f-<region>` is the region's own factor and `--f-<region>-<part>` the part's own
 *  (for em font sizes, which already inherit the rest). */
export function sizeVars(text: Record<string, number> | undefined, fontScale: number): Record<string, string> {
  const scale = fontScale > 0 ? fontScale : 1;
  const vars: Record<string, string> = {};
  for (const r of REGIONS) {
    const k = scale * factor(text, r.key);
    vars[`--k-${r.key}`] = round(k);
    vars[`--f-${r.key}`] = round(factor(text, r.key));
    for (const p of r.parts) {
      const f = factor(text, `${r.key}.${p.key}`);
      vars[`--k-${r.key}-${p.key}`] = round(k * f);
      vars[`--f-${r.key}-${p.key}`] = round(f);
    }
  }
  return vars;
}
