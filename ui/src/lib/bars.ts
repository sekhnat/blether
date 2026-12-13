// Android's status and navigation bars take the theme's background (MainActivity.setBars):
// the colour at the top of the page, under any dialog, and whether it is light.

/** Dialogs, menus and their backdrops: not what the bars should match. */
const OVER = '.backdrop, [role="dialog"], [role="menu"], [role="alertdialog"]';

let canvas: CanvasRenderingContext2D | null = null;

/** Any CSS colour as `[r, g, b, a]` (0–255), through a canvas: themes use oklch, color-mix…. */
export function rgba(css: string): [number, number, number, number] | null {
  canvas ??= Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
  if (!canvas || !css) return null;
  canvas.clearRect(0, 0, 1, 1);
  canvas.fillStyle = '#000';
  canvas.fillStyle = css;
  canvas.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = canvas.getImageData(0, 0, 1, 1).data;
  return [r, g, b, a];
}

/** `#rrggbb`. */
export function hex([r, g, b]: readonly number[]): string {
  return '#' + [r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('');
}

/** Whether dark icons stand out more than light ones over a colour (WCAG relative luminance:
 *  above 0.179, black has the greater contrast). */
export function isLight([r, g, b]: readonly number[]): boolean {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) > 0.179;
}

/** The first opaque background at the top edge of the page, not counting dialogs, else the
 *  page's own (`--bg`). */
export function topColor(): [number, number, number] | null {
  for (const el of document.elementsFromPoint(window.innerWidth / 2, 1)) {
    if (el.closest(OVER)) continue;
    const c = rgba(getComputedStyle(el).backgroundColor);
    if (c && c[3] === 255) return [c[0], c[1], c[2]];
  }
  const c = rgba(getComputedStyle(document.documentElement).getPropertyValue('--bg').trim());
  return c ? [c[0], c[1], c[2]] : null;
}
