import { describe, expect, it } from 'vitest';
import { connectionsSummary, statusText } from './status';
import type { Status } from './types';

const st = (s: Partial<Status>): Status => ({
  state: 'idle',
  profile_id: null,
  message: null,
  retry_in_ms: null,
  problem: null,
  weechat_version: null,
  reason: null,
  latency_ms: null,
  offline_history: false,
  ...s,
});

describe('statusText', () => {
  it('says the state, with the latency once known', () => {
    expect(statusText(st({}))).toBe('Offline');
    expect(statusText(st({ state: 'connected' }))).toBe('Connected');
    expect(statusText(st({ state: 'connected', latency_ms: 12 }))).toBe('Connected · 12 ms');
    expect(statusText(st({ state: 'connected', latency_ms: 12 }), { short: true, connected: 'wss' })).toBe('wss · 12 ms');
    expect(statusText(st({ state: 'connected', latency_ms: 12 }), { short: true, connected: '' })).toBe('');
    expect(statusText(st({ state: 'failed' }), { short: true })).toBe('failed');
  });

  it('counts down to the next attempt', () => {
    expect(statusText(st({ state: 'reconnecting', retry_in_ms: 3500 }))).toBe('Reconnecting in 4s');
    expect(statusText(st({ state: 'reconnecting' }), { short: true })).toBe('reconnecting…');
  });

  it('says why WeeChat went away instead', () => {
    expect(statusText(st({ state: 'connected', reason: 'restarting' }), { short: true, connected: '' })).toBe('weechat restarting…');
    expect(statusText(st({ state: 'reconnecting', reason: 'restarting', retry_in_ms: 200 }))).toBe('WeeChat is restarting…');
    expect(statusText(st({ state: 'reconnecting', reason: 'stopped', retry_in_ms: 8000 }))).toBe('WeeChat stopped · retrying in 8s');
    expect(statusText(st({ state: 'connecting', reason: 'stopped' }), { short: true })).toBe('weechat stopped · retrying…');
    // Gone with the connection.
    expect(statusText(st({ state: 'idle', reason: 'stopped' }))).toBe('Offline');
  });
});

describe('connectionsSummary', () => {
  it('counts each state, and shows the worst', () => {
    expect(connectionsSummary([st({ state: 'connected' }), st({ state: 'connected' })])).toEqual({ state: 'connected', text: '2 connected' });
    expect(connectionsSummary([st({ state: 'connected' }), st({ state: 'reconnecting' })])).toEqual({ state: 'reconnecting', text: '1 connected · 1 connecting' });
    expect(connectionsSummary([st({ state: 'connected' }), st({ state: 'failed' }), st({ state: 'connecting' })])).toEqual({
      state: 'failed',
      text: '1 connected · 1 connecting · 1 failed',
    });
    expect(connectionsSummary([])).toEqual({ state: 'idle', text: 'Offline' });
  });
});
