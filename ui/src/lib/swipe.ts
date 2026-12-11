/** A finished touch movement that opens or closes the buffer drawer (Android): clearly
 *  sideways (more than twice as far as it moved up or down), at least `MIN_DX` px, and quick.
 *  Anything else is left to scrolling, taps and long presses. */
export const MIN_DX = 60;
export const MAX_MS = 600;

export function classifySwipe(dx: number, dy: number, ms: number): 'open' | 'close' | null {
  if (ms > MAX_MS || Math.abs(dx) < MIN_DX || Math.abs(dx) <= 2 * Math.abs(dy)) return null;
  return dx > 0 ? 'open' : 'close';
}

/** Where a swipe must not start: text being edited, menus and dialogs, and things that
 *  scroll sideways themselves (code blocks, wide tables). */
export function swipeBlocked(target: EventTarget | null): boolean {
  let el = target instanceof Element ? target : null;
  if (el?.closest('input, textarea, select, [contenteditable], [role=menu], [role=dialog], [role=alertdialog], .composer-wrap')) return true;
  for (; el && el !== document.body; el = el.parentElement) {
    if (el.scrollWidth > el.clientWidth + 1) {
      const x = getComputedStyle(el).overflowX;
      if (x === 'auto' || x === 'scroll') return true;
    }
  }
  return false;
}
