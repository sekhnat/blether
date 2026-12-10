import { describe, expect, it } from 'vitest';
import session from './fixtures/session.json';
import { ignoreMask, ircCommand, lastLineOf, nickMenu, onlyLink, quoteText } from './menus';
import type { BufferMeta, BufferSnapshot, LineView } from './types';

const buffers = (session.final as unknown as { buffers: BufferSnapshot[] }).buffers;
const base = buffers.find((b) => b.meta.name === 'core.#rust')!.meta;
const meta = (over: Partial<BufferMeta>): BufferMeta => ({ ...base, ...over });

describe('nickMenu', () => {
  it('offers IRC commands in IRC buffers only, operator commands in channels', () => {
    expect(nickMenu(meta({ plugin: 'core', kind: 'channel' }))).toEqual(['mention']);
    expect(nickMenu(meta({ plugin: 'irc', kind: 'private' }))).toEqual(['mention', 'query', 'whois', 'watch', '|', 'ignore', 'ignores']);
    expect(nickMenu(meta({ plugin: 'irc', kind: 'private' }), true)).toContain('unwatch');
    expect(ircCommand('watch', 'bob')).toBeNull();
    const channel = nickMenu(meta({ plugin: 'irc', kind: 'channel' }));
    expect(channel).toContain('kickban');
    expect(channel.indexOf('op')).toBeGreaterThan(channel.indexOf('whois'));
  });
});

describe('ircCommand', () => {
  it('builds the WeeChat commands', () => {
    expect(ircCommand('mention', 'bob')).toBeNull();
    expect(ircCommand('query', 'bob')).toBe('/query bob');
    expect(ircCommand('whois', 'bob')).toBe('/whois bob');
    expect(ircCommand('devoice', 'bob')).toBe('/devoice bob');
    expect(ircCommand('kick', 'bob', { reason: '  spam  ' })).toBe('/kick bob spam');
    expect(ircCommand('kickban', 'bob', { reason: '' })).toBe('/kickban bob');
    expect(ircCommand('ignore', 'bob', { mask: 'b@example.org', server: 'libera' })).toBe('/ignore addreplace b@example.org libera');
    expect(ircCommand('ignore', 'bob')).toBe('/ignore addreplace bob');
    expect(ircCommand('ignores', 'bob')).toBe('/ignore list');
  });
});

describe('ignoreMask and lastLineOf', () => {
  const line = (nick: string, tags: string[]): LineView =>
    ({ id: 1, y: -1, date: 0, displayed: true, highlight: false, notify_level: 1, prefix: [], message: [], tags, nick, self_msg: false, event: false });
  it('uses user@host from the host tag, else the nick', () => {
    expect(ignoreMask('bob', ['irc_privmsg', 'nick_bob', 'host_~b@example.org'])).toBe('~b@example.org');
    expect(ignoreMask('bob', ['nick_bob'])).toBe('bob');
    expect(ignoreMask('bob', ['host_junk'])).toBe('bob');
  });
  it('finds the latest line by a nick that carries a host', () => {
    const lines = [line('bob', ['host_a@x']), line('alice', ['host_c@z']), line('bob', ['host_b@y']), line('bob', [])];
    expect(lastLineOf('bob', lines)?.tags).toEqual(['host_b@y']);
    expect(lastLineOf('carol', lines)).toBeNull();
  });
});

describe('quoteText and onlyLink', () => {
  it('quotes on one line, at most 400 characters', () => {
    expect(quoteText('alice', 'hello\n  world ')).toBe('alice: hello world');
    expect(quoteText(null, 'x')).toBe('x');
    const long = quoteText('a', 'é'.repeat(1000));
    expect(Array.from(long)).toHaveLength(400);
    expect(long.endsWith('…')).toBe(true);
  });
  it('finds a single link', () => {
    expect(onlyLink([{ text: 'see ' }, { text: 'https://a', href: 'https://a' }])).toBe('https://a');
    expect(onlyLink([{ text: 'a', href: 'https://a' }, { text: 'a', href: 'https://a' }])).toBe('https://a');
    expect(onlyLink([{ text: 'a', href: 'https://a' }, { text: 'b', href: 'https://b' }])).toBeNull();
    expect(onlyLink([{ text: 'none' }])).toBeNull();
  });
});
