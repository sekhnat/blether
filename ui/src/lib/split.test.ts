import { describe, expect, it } from 'vitest';
import { closePane, focusPane, openBeside, type Panes } from './split';

const one: Panes = { current: 1, split: null, left: true, marker: 10, splitMarker: null };

describe('split view', () => {
  it('opens a buffer beside the current one, on the right, with its own marker', () => {
    expect(openBeside(one, 2, 20)).toEqual({ current: 1, split: 2, left: true, marker: 10, splitMarker: 20 });
    expect(openBeside(one, 1, 20)).toBe(one);
    expect(openBeside({ ...one, current: null }, 2, 20).split).toBeNull();
  });

  it('moves the focus to the other pane: the panes keep their sides, and each its marker', () => {
    const split = openBeside(one, 2, 20);
    const moved = focusPane(split, 2);
    expect(moved).toEqual({ current: 2, split: 1, left: false, marker: 20, splitMarker: 10 });
    // And back.
    expect(focusPane(moved, 1)).toEqual(split);
    // The current pane, or another buffer: nothing changes.
    expect(focusPane(split, 1)).toBe(split);
    expect(focusPane(split, 3)).toBe(split);
  });

  it('closes either pane: the other stays, as the only one', () => {
    const split = openBeside(one, 2, 20);
    expect(closePane(split, 2)).toEqual(one);
    expect(closePane(split, 1)).toEqual({ current: 2, split: null, left: true, marker: 20, splitMarker: null });
    expect(closePane(one, 1)).toBe(one);
  });

  it('opens another buffer beside, in the other pane, keeping the sides', () => {
    const moved = focusPane(openBeside(one, 2, 20), 2); // 2 typed in, on the right
    expect(openBeside(moved, 3, 30)).toEqual({ current: 2, split: 3, left: false, marker: 20, splitMarker: 30 });
  });
});
