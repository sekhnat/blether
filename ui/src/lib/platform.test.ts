import { describe, expect, it } from 'vitest';
import { platformText, viewport } from './platform';

describe('platformText', () => {
  it('leaves desktop wording alone on the desktop', () => {
    const t = "Kept in drafts.json in Blether's data folder (~/.local/share/blether). Right-click a nick.";
    expect(platformText(t, false)).toBe(t);
  });
  it('words help for touch and private storage on Android', () => {
    expect(platformText("Kept in drafts.json in Blether's data folder (~/.local/share/blether), readable only by you.", true)).toBe(
      "Kept in drafts.json in Blether's data folder, readable only by you.",
    );
    expect(platformText('Pin a buffer from its right-click menu.', true)).toBe('Pin a buffer from its long-press menu.');
    expect(platformText('None yet: right-click a nick and choose Watch.', true)).toBe('None yet: long-press a nick and choose Watch.');
    expect(platformText('Kept on this computer until they expire (12 hours).', true)).toBe('Kept on this device until they expire (12 hours).');
    expect(platformText('Settings (Ctrl+,)', true)).toBe('Settings');
    expect(platformText('Newer (Shift+Enter)', true)).toBe('Newer');
    expect(platformText('#rust (Alt+3)', true)).toBe('#rust');
    expect(platformText('Send (Enter)', true)).toBe('Send');
  });
});

describe('viewport', () => {
  it('lets the page be zoomed on the desktop (WCAG 1.4.4)', () => {
    expect(viewport(false)).not.toMatch(/user-scalable|maximum-scale/);
  });
  it('keeps the app from being pinch-zoomed on Android', () => {
    expect(viewport(true)).toMatch(/user-scalable=no/);
    expect(viewport(true)).toMatch(/maximum-scale=1/);
  });
});
