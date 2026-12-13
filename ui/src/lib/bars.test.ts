import { describe, expect, it } from 'vitest';
import { hex, isLight } from './bars';

describe('system bar colours', () => {
  it('writes #rrggbb', () => {
    expect(hex([5, 6, 8])).toBe('#050608');
    expect(hex([255, 128, 0])).toBe('#ff8000');
  });

  it('asks for dark icons only over light backgrounds', () => {
    expect(isLight([5, 6, 8])).toBe(false); // Cyber
    expect(isLight([20, 21, 27])).toBe(false); // Dark
    expect(isLight([255, 255, 255])).toBe(true); // Light
    expect(isLight([243, 239, 228])).toBe(true); // a paper look
    expect(isLight([110, 110, 110])).toBe(false); // mid grey: white icons read better
    expect(isLight([150, 150, 150])).toBe(true);
  });
});
