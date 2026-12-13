// Split view (W3): two buffers side by side. One pane is typed in, `current` (what the rest of
// the app calls the current buffer); the other shows `split`. The panes keep their sides when
// the focus moves between them (`left`: the current pane is the left one), and each keeps its
// own "new" marker.

export interface Panes {
  current: number | null;
  split: number | null;
  /** Whether the current pane is on the left. */
  left: boolean;
  /** The "new" marker of the current pane's buffer, and of the other's. */
  marker: number | null;
  splitMarker: number | null;
}

/** A buffer opened beside the current one (on the right). */
export function openBeside(p: Panes, id: number, marker: number | null): Panes {
  if (p.current === null || id === p.current) return p;
  return { ...p, split: id, splitMarker: marker, left: p.split === null ? true : p.left };
}

/** The other pane is typed in: it becomes current, and each keeps its side and its marker. */
export function focusPane(p: Panes, id: number): Panes {
  if (p.current === null || p.split === null || id !== p.split) return p;
  return { current: p.split, split: p.current, left: !p.left, marker: p.splitMarker, splitMarker: p.marker };
}

/** A pane closed: the split ends, and the other pane's buffer stays (current). */
export function closePane(p: Panes, id: number): Panes {
  if (p.split === null) return p;
  if (id === p.split) return { ...p, split: null, splitMarker: null, left: true };
  if (id === p.current) return { current: p.split, split: null, left: true, marker: p.splitMarker, splitMarker: null };
  return p;
}
