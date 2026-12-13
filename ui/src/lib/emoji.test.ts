import { describe, expect, it } from 'vitest';
import { acceptEmoji, emojiQuery, loadEmoji, matchEmoji } from './emoji';

describe('emojiQuery', () => {
  it('is the shortcode typed before the caret, at the start of a word', () => {
    expect(emojiQuery(':smi', 4)).toBe('smi');
    expect(emojiQuery('hello :Thumbs', 13)).toBe('thumbs');
    expect(emojiQuery(':s', 2)).toBeNull();
    expect(emojiQuery('time 12:30', 10)).toBeNull();
    expect(emojiQuery('a :smile: b', 11)).toBeNull();
    expect(emojiQuery(':smile', 3)).toBe('sm');
  });
});

describe('matchEmoji', async () => {
  const { emoji, groups } = await loadEmoji();

  it('loads the groups and the emoji with their shortcodes', () => {
    expect(groups[0]).toBe('Smileys & emotion');
    expect(emoji.length).toBeGreaterThan(1500);
    expect(emoji.find((e) => e.char === '😄')?.codes).toContain('smile');
  });

  it('puts shortcodes starting with the query first, then names and keywords', () => {
    expect(matchEmoji(emoji, 'smile', 5)[0].char).toBe('😄');
    expect(matchEmoji(emoji, 'thumbsup', 3)[0].char).toBe('👍');
    expect(matchEmoji(emoji, ':heart:', 1)[0].char).toBe('❤️');
    expect(matchEmoji(emoji, 'crab', 3).map((e) => e.char)).toContain('🦀');
    expect(matchEmoji(emoji, 'zzzzzz', 5)).toEqual([]);
    expect(matchEmoji(emoji, 'face', 8)).toHaveLength(8);
  });
});

describe('acceptEmoji', () => {
  it('replaces the shortcode before the caret', () => {
    expect(acceptEmoji('nice :thu', 9, '👍')).toEqual({ text: 'nice 👍', cursor: 7 });
    expect(acceptEmoji(':cra and more', 4, '🦀')).toEqual({ text: '🦀 and more', cursor: 2 });
  });
});
