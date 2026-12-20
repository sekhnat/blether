import { describe, expect, it } from 'vitest';
import { backdrop, focusLost, isTab, trapTarget } from './dialog';

describe('trapTarget', () => {
  const items = ['first', 'middle', 'last'];

  it('wraps Tab from the last to the first, and Shift+Tab from the first to the last', () => {
    expect(trapTarget(items, 'last', false)).toBe('first');
    expect(trapTarget(items, 'first', true)).toBe('last');
  });

  it('leaves the moves inside the dialog to the browser', () => {
    expect(trapTarget(items, 'first', false)).toBeNull();
    expect(trapTarget(items, 'middle', true)).toBeNull();
  });

  it('brings the focus in from outside the dialog', () => {
    expect(trapTarget(items, null, false)).toBe('first');
    expect(trapTarget(items, 'elsewhere', false)).toBe('first');
    expect(trapTarget(items, 'elsewhere', true)).toBe('last');
  });

  it('does nothing in a dialog with nothing to focus', () => {
    expect(trapTarget([], 'elsewhere', false)).toBeNull();
  });
});

describe('focusLost', () => {
  const body = { contains: () => false } as unknown as Element;
  const inside = {} as Element;
  const elsewhere = {} as Element;
  const dialog = { contains: (e: Element) => e === inside } as unknown as Element;

  it('puts the focus back when it is on nothing or still in the closed dialog', () => {
    expect(focusLost(null, body, dialog)).toBe(true);
    expect(focusLost(body, body, dialog)).toBe(true);
    expect(focusLost(inside, body, dialog)).toBe(true);
  });

  it('leaves it where whatever closed the dialog moved it', () => {
    expect(focusLost(elsewhere, body, dialog)).toBe(false);
  });
});

describe('isTab', () => {
  it('knows Tab by its key or, where WebKitGTK leaves Shift+Tab unidentified, by its code', () => {
    expect(isTab({ key: 'Tab', code: 'Tab' })).toBe(true);
    expect(isTab({ key: 'Unidentified', code: 'Tab' })).toBe(true);
    expect(isTab({ key: 'Unidentified', code: 'Unidentified' })).toBe(false);
    expect(isTab({ key: 'a', code: 'KeyA' })).toBe(false);
  });
});

describe('backdrop', () => {
  // The backdrop, and what it holds (a click inside the dialog reaches the backdrop too).
  const setup = (options: Omit<Parameters<typeof backdrop>[1], 'close'>) => {
    const node = new EventTarget();
    let closed = 0;
    const action = backdrop(node as unknown as HTMLElement, { close: () => closed++, ...options });
    const click = (inside = false) => {
      const e = new Event('click');
      // One inside the dialog bubbles up to the backdrop, from what was clicked.
      if (inside) Object.defineProperty(e, 'target', { value: {} });
      node.dispatchEvent(e);
    };
    const key = (key: string) => node.dispatchEvent(Object.assign(new Event('keydown', { cancelable: true }), { key }));
    return { closed: () => closed, action, click, key };
  };

  it('closes on a click on the backdrop itself, not on one inside', () => {
    const t = setup({});
    t.click(true);
    expect(t.closed()).toBe(0);
    t.click();
    expect(t.closed()).toBe(1);
  });

  it('does not close on a click where the dialog asks to be answered', () => {
    const t = setup({ outside: false });
    t.click();
    expect(t.closed()).toBe(0);
  });

  it('closes on Escape, unless it may not close now; other keys go to onKey', () => {
    let busy = true;
    const keys: string[] = [];
    const t = setup({ canClose: () => !busy, onKey: (e: KeyboardEvent) => keys.push(e.key) });
    t.key('Escape');
    expect(t.closed()).toBe(0);
    busy = false;
    t.key('Escape');
    expect(t.closed()).toBe(1);
    t.key('Enter');
    expect(t.closed()).toBe(1);
    expect(keys).toEqual(['Enter']);
  });

  it('stops working once destroyed', () => {
    const t = setup({});
    t.action.destroy();
    t.click();
    t.key('Escape');
    expect(t.closed()).toBe(0);
  });
});
