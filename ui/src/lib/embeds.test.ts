import { describe, expect, it } from 'vitest';
import { FRAME_HOSTS, MAX_EMBEDS, PROVIDERS, detectEmbeds, mentionsNsfw } from './embeds';

const one = (url: string, opts = {}) => {
  const e = detectEmbeds([url], opts);
  return e.length ? { provider: e[0].provider, kind: e[0].kind, src: e[0].src } : null;
};

describe('detectEmbeds', () => {
  it.each([
    ['https://www.youtube.com/watch?v=dQw4w9WgXcQ', 'youtube', 'https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg'],
    ['https://youtu.be/dQw4w9WgXcQ?t=1m30s', 'youtube', 'https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg'],
    ['https://youtube.com/shorts/dQw4w9WgXcQ', 'youtube', 'https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg'],
    ['https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC', 'spotify', 'https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC'],
    ['https://open.spotify.com/intl-de/album/4uLU6hMCjMI75M1A2tKUQC', 'spotify', 'https://open.spotify.com/embed/album/4uLU6hMCjMI75M1A2tKUQC'],
    [
      'https://soundcloud.com/artist/a-track',
      'soundcloud',
      'https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fartist%2Fa-track&auto_play=false&visual=false',
    ],
    ['https://www.mixcloud.com/someone/a-mix/', 'mixcloud', 'https://player-widget.mixcloud.com/?feed=%2Fsomeone%2Fa-mix%2F&hide_cover=1&mini=1'],
    ['https://streamable.com/abc12', 'streamable', 'https://streamable.com/e/abc12'],
    ['https://www.tiktok.com/@someone/video/7234567890123456789', 'tiktok', 'https://www.tiktok.com/embed/v2/7234567890123456789'],
    ['https://asciinema.org/a/335480', 'asciinema', 'https://asciinema.org/a/335480/iframe'],
    ['https://maps.google.com/maps?q=Lahore', 'googlemaps', 'https://www.google.com/maps?q=Lahore&output=embed'],
    ['https://www.google.com/maps/place/Lahore', 'googlemaps', 'https://www.google.com/maps/place/Lahore?output=embed'],
    ['https://giphy.com/gifs/cat-funny-JIX9t2j0ZTN9S', 'giphy', 'https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif'],
    ['https://www.yr.no/en/forecast/daily-table/2-2643743/United%20Kingdom/England/London', 'yr', 'https://www.yr.no/en/content/2-2643743/meteogram.svg'],
    ['https://gist.github.com/someone/0123456789abcdef0123', 'gist', 'gist:0123456789abcdef0123'],
    ['https://pastebin.com/AbCd1234', 'pastebin', 'pastebin:AbCd1234'],
    ['https://pastebin.com/raw/AbCd1234', 'pastebin', 'pastebin:AbCd1234'],
    ['https://example.org/cat.PNG', 'image', 'https://example.org/cat.PNG'],
    ['https://example.org/a/b.jpeg?size=large', 'image', 'https://example.org/a/b.jpeg?size=large'],
    ['http://i.imgur.com/abc.png', 'image', 'https://i.imgur.com/abc.png'],
    ['https://www.dropbox.com/s/abc123/cat.jpg?dl=0', 'image', 'https://www.dropbox.com/s/abc123/cat.jpg?dl=1'],
    ['https://example.org/song.opus', 'audio', 'https://example.org/song.opus'],
    ['https://example.org/clip.webm', 'video', 'https://example.org/clip.webm'],
    ['https://i.imgur.com/abc.gifv', 'video', 'https://i.imgur.com/abc.mp4'],
    ['https://share.riseup.net/#abcdefghijklmnopqrstuv', 'up1', 'https://share.riseup.net/#abcdefghijklmnopqrstuv'],
  ])('%s → %s', (url, provider, src) => {
    expect(one(url, { up1Servers: ['https://share.riseup.net/'] })).toMatchObject({ provider, src });
  });

  it.each([
    'https://notyoutube.com/watch?v=dQw4w9WgXcQ',
    'https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ',
    'https://www.youtube.com/watch?v=short',
    // Players that do not work inside Blether (see embeds.ts).
    'https://www.twitch.tv/somechannel',
    'https://clips.twitch.tv/FunnyClip',
    'https://www.dailymotion.com/video/x8abcd1',
    'https://www.allocine.fr/videokast/video-19591247/',
    'https://evilspotify.com/track/4uLU6hMCjMI75M1A2tKUQC',
    'https://soundcloud.com/justartist',
    'https://example.org/page.html',
    'https://example.org/png',
    'https://example.org/archive.png.zip',
    'ftp://example.org/cat.png',
    'not a url',
    'https://share.riseup.net/',
    'https://share.riseup.net/#short',
    'https://other.example/#abcdefghijklmnopqrstuv',
  ])('no preview for %s', (url) => {
    expect(one(url, { up1Servers: ['https://share.riseup.net/'] })).toBeNull();
  });

  it('a YouTube thumbnail opens the video in the browser', () => {
    const [e] = detectEmbeds(['https://youtu.be/dQw4w9WgXcQ?t=90']);
    expect(e).toMatchObject({ kind: 'image', open: 'https://youtu.be/dQw4w9WgXcQ?t=90' });
  });

  it('respects provider switches, deduplicates and limits', () => {
    expect(one('https://www.youtube.com/watch?v=dQw4w9WgXcQ', { providers: { youtube: false } })).toBeNull();
    expect(one('https://example.org/cat.png', { providers: { image: false } })).toBeNull();
    expect(one('https://share.riseup.net/#abcdefghijklmnopqrstuv')).toBeNull(); // no Up1 servers given
    const urls = ['https://a.org/1.png', 'https://a.org/1.png', ...[2, 3, 4, 5, 6].map((n) => `https://a.org/${n}.png`)];
    const e = detectEmbeds(urls);
    expect(e.length).toBe(MAX_EMBEDS);
    expect(e.map((x) => x.src)).toEqual(['https://a.org/1.png', 'https://a.org/2.png', 'https://a.org/3.png', 'https://a.org/4.png']);
  });

  it('frames only load from the hosts the CSP allows', () => {
    const frameUrls = [
      'https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC',
      'https://soundcloud.com/a/b',
      'https://www.mixcloud.com/a/b/',
      'https://streamable.com/abc12',
      'https://www.tiktok.com/@a/video/1',
      'https://asciinema.org/a/1',
      'https://maps.google.com/maps?q=x',
    ];
    const frames = detectEmbeds(frameUrls.slice(0, 4)).concat(detectEmbeds(frameUrls.slice(4)));
    expect(frames.length).toBe(frameUrls.length);
    for (const f of frames) {
      expect(f.kind).toBe('frame');
      expect(FRAME_HOSTS).toContain(new URL(f.src).origin);
    }
    expect(PROVIDERS.filter((p) => p.frame).every((p) => frames.some((f) => f.provider === p.id))).toBe(true);
  });

  it('NSFW guard', () => {
    expect(mentionsNsfw('this is NSFW!')).toBe(true);
    expect(mentionsNsfw('(nsfw) https://x/y.png')).toBe(true);
    expect(mentionsNsfw('a cat https://x/y.png')).toBe(false);
  });
});
