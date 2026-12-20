import { describe, expect, it } from 'vitest';
import { focusLost, isTab, trapTarget } from './dialog';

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
