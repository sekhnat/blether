// What every modal dialog does for the keyboard (WCAG 2.1: 2.1.2, 2.4.3), as a Svelte action on
// its `.dialog` element (`use:modal`): it is marked modal for screen readers, Tab and Shift+Tab
// stay inside it, and the focus goes back where it was when it closes. Each dialog closes on
// Escape itself (or through App's keys, for Settings).

/** What Tab can reach in a dialog, in order. */
const FOCUSABLE = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'summary',
  '[tabindex]',
]
  // Taken out of the Tab order (a list's options, chosen with the arrows).
  .map((s) => `${s}:not([tabindex="-1"])`)
  .join(', ');

/** Where Tab (Shift+Tab with `back`) goes from `current` among a dialog's focusable `items`, in
 *  order: around at either end, or in from outside them; `null` where the browser's own move
 *  stays inside. */
export function trapTarget<T>(items: readonly T[], current: T | null, back: boolean): T | null {
  if (items.length === 0) return null;
  const last = items[items.length - 1];
  const i = current === null ? -1 : items.indexOf(current);
  if (i < 0) return back ? last : items[0];
  if (back && i === 0) return last;
  if (!back && i === items.length - 1) return items[0];
  return null;
}

/** Tab, with or without Shift: WebKitGTK can give Shift+Tab as an "Unidentified" key, with the
 *  Tab key's code. */
export function isTab(e: { key: string; code: string }): boolean {
  return e.key === 'Tab' || e.code === 'Tab';
}

/** The focus left alone by whatever closed the dialog: on nothing, or still inside it. */
export function focusLost(active: Element | null, body: Element, dialog: Element): boolean {
  return active === null || active === body || dialog.contains(active);
}

/** The dialogs open, the newest last: only the one on top keeps the focus. */
const open: HTMLElement[] = [];

export function modal(node: HTMLElement) {
  node.setAttribute('aria-modal', 'true');
  const opener = document.activeElement;
  open.push(node);
  const focusables = () =>
    [...node.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.getClientRects().length > 0 && !el.closest('[inert]'));
  const onKey = (e: KeyboardEvent) => {
    if (!isTab(e) || e.ctrlKey || e.altKey || e.metaKey || e.defaultPrevented || open.at(-1) !== node) return;
    const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const target = trapTarget(focusables(), active, e.shiftKey);
    if (target) {
      e.preventDefault();
      target.focus();
    }
  };
  // On the document: Tab is caught even with the focus outside the dialog (on its backdrop).
  document.addEventListener('keydown', onKey);
  return {
    destroy() {
      document.removeEventListener('keydown', onKey);
      open.splice(open.indexOf(node), 1);
      // Back where it was, unless whatever closed the dialog moved it on purpose.
      if (opener instanceof HTMLElement && opener.isConnected && focusLost(document.activeElement, document.body, node)) opener.focus();
    },
  };
}

export type Backdrop = {
  /** Closes what the backdrop holds. */
  close: () => void;
  /** `false` where a click outside must not close it (a question to answer, a setup to finish). */
  outside?: boolean;
  /** `false` while it may not close (busy). */
  canClose?: () => boolean;
  /** Other keys pressed inside. */
  onKey?: (e: KeyboardEvent) => void;
  /** Keys pressed inside, before what has the focus sees them. */
  onKeyCapture?: (e: KeyboardEvent) => void;
};

/** A dialog's backdrop, or a drawer's scrim, as a Svelte action (`use:backdrop={{ close }}`): a
 *  click on it, outside what it holds, closes that, and so does Escape pressed inside. Each has
 *  a keyboard equivalent (Escape, the dialog's own buttons), so the plain element is no control. */
export function backdrop(node: HTMLElement, options: Backdrop) {
  let o = options;
  const onClick = (e: Event) => {
    if (e.target === node && o.outside !== false) o.close();
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      if (o.canClose?.() === false) return;
      e.stopPropagation();
      o.close();
    } else o.onKey?.(e);
  };
  const onKeyCapture = (e: KeyboardEvent) => o.onKeyCapture?.(e);
  node.addEventListener('click', onClick);
  node.addEventListener('keydown', onKeyDown as EventListener);
  node.addEventListener('keydown', onKeyCapture as EventListener, true);
  return {
    update(next: Backdrop) {
      o = next;
    },
    destroy() {
      node.removeEventListener('click', onClick);
      node.removeEventListener('keydown', onKeyDown as EventListener);
      node.removeEventListener('keydown', onKeyCapture as EventListener, true);
    },
  };
}
