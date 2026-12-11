import { describe, expect, it } from 'vitest';
import { classifySwipe } from './swipe';

describe('classifySwipe', () => {
  it('opens on a quick swipe right and closes on one left', () => {
    expect(classifySwipe(120, 10, 200)).toBe('open');
    expect(classifySwipe(-120, -20, 300)).toBe('close');
  });
  it('leaves short, slow and mostly vertical movements alone', () => {
    expect(classifySwipe(40, 0, 100)).toBeNull();
    expect(classifySwipe(200, 0, 900)).toBeNull();
    expect(classifySwipe(100, 60, 200)).toBeNull();
    expect(classifySwipe(5, 300, 200)).toBeNull();
  });
});
