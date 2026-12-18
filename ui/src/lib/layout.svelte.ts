// Which panels fit beside the chat at the window's current width. Below SIDEBAR_INLINE_MIN the
// buffer list becomes a drawer; below NICKLIST_INLINE_MIN the member list becomes an overlay
// (opened from the header), instead of being hidden.
export const SIDEBAR_INLINE_MIN = 720;
export const NICKLIST_INLINE_MIN = 1000;
/** From this width two buffers can be shown side by side (split view, W3). */
export const SPLIT_MIN = 1200;
/** Below this width (a phone) the buffer header keeps only its main buttons: the rest go in its More menu. */
export const HEADER_FULL_MIN = 600;

class Layout {
  sidebarInline = $state(true);
  nicklistInline = $state(true);
  /** Wide enough for a split view. */
  splitFits = $state(true);
  /** Wide enough for every button of the buffer header (narrower: a phone). */
  headerFull = $state(true);
  /** The buffer list drawer, when the sidebar is not inline. */
  sidebarOpen = $state(false);
  /** The member list overlay, when the nicklist is not inline. */
  nicklistOpen = $state(false);

  constructor() {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const watch = (min: number, set: (v: boolean) => void) => {
      const q = window.matchMedia(`(min-width: ${min}px)`);
      set(q.matches);
      q.addEventListener('change', (e) => set(e.matches));
    };
    watch(SIDEBAR_INLINE_MIN, (v) => {
      this.sidebarInline = v;
      if (v) this.sidebarOpen = false;
    });
    watch(SPLIT_MIN, (v) => (this.splitFits = v));
    watch(HEADER_FULL_MIN, (v) => (this.headerFull = v));
    watch(NICKLIST_INLINE_MIN, (v) => {
      this.nicklistInline = v;
      if (v) this.nicklistOpen = false;
    });
  }

  /** Close the drawer and the overlay (a buffer was chosen, or Escape). Returns whether one was open. */
  closePanels(): boolean {
    const was = this.sidebarOpen || this.nicklistOpen;
    this.sidebarOpen = false;
    this.nicklistOpen = false;
    return was;
  }
}

export const layout = new Layout();
