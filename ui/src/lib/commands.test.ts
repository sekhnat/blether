import { describe, expect, it } from 'vitest';
import HELP from './command-help.json';
import { commandHelp, loadCommandHelp } from './command-help.svelte';
import { acceptCommand, commandQuery, dangerousCommand, mayAsk, typedCommand } from './commands';

describe('commandQuery', () => {
  it('is the command word up to the caret', () => {
    expect(commandQuery('/', 1)).toBe('/');
    expect(commandQuery('/jo', 3)).toBe('/jo');
    expect(commandQuery('/jo #rust', 3)).toBe('/jo');
  });
  it('is nothing past the first word, inside a word, or for text', () => {
    expect(commandQuery('/join #a', 6)).toBeNull();
    expect(commandQuery('/join', 2)).toBeNull();
    expect(commandQuery('//x', 3)).toBeNull();
    expect(commandQuery('hello', 5)).toBeNull();
    expect(commandQuery(' /quit', 6)).toBeNull();
    expect(commandQuery('', 0)).toBeNull();
  });
});

describe('acceptCommand', () => {
  it('replaces the first word and puts the caret after the space', () => {
    expect(acceptCommand('/jo', '/join')).toEqual({ text: '/join ', cursor: 6 });
    expect(acceptCommand('/jo #rust', '/join')).toEqual({ text: '/join #rust', cursor: 6 });
    expect(acceptCommand('/', '/away')).toEqual({ text: '/away ', cursor: 6 });
  });
});

describe('dangerousCommand', () => {
  const asks = (t: string) => dangerousCommand(t) !== null;

  it('asks for commands that stop WeeChat or cut Blether off', () => {
    for (const t of ['/quit', '/QUIT', '/quit -yes bye', '/bye', '/exit', '/signoff', '/upgrade', '/upgrade -yes', '/upgrade -quit']) {
      expect(asks(t), t).toBe(true);
    }
    expect(dangerousCommand('/Quit now')).toMatchObject({ command: '/Quit' });
    expect(dangerousCommand('/upgrade -quit')?.message).toMatch(/stops WeeChat/);
    for (const t of ['/relay del api', '/relay stop api', '/relay restart api', '/plugin unload relay', '/plugin reload']) {
      expect(asks(t), t).toBe(true);
    }
  });

  it('asks for what cannot be undone or runs code', () => {
    for (const t of [
      '/exec ls',
      '/unset weechat.look.*',
      '/reload',
      '/secure del pw',
      '/secure passphrase x',
      '/secure decrypt -discard',
      '/server del libera',
      '/trigger del t',
      '/trigger default -yes',
      '/filter del f',
      '/alias del a',
      '/proxy del p',
      '/bar del b',
      '/layout del l',
      '/key resetall -yes',
      '/key reset ctrl-a',
      '/script remove go.py',
      '/script unload go',
      '/python unload',
      '/perl reload',
    ]) {
      expect(asks(t), t).toBe(true);
    }
  });

  it('asks for what acts on other people or many buffers', () => {
    for (const t of ['/kick bob', '/k bob', '/kickban bob', '/kb bob', '/ban bob', '/kill bob x', '/die', '/restart', '/squit x', '/allchan /part', '/allserv /away', '/allpv hi', '/allbuf /clear']) {
      expect(asks(t), t).toBe(true);
    }
  });

  it('runs other commands and their harmless forms at once', () => {
    for (const t of [
      '/upgrade -save',
      '/exec',
      '/exec -list',
      '/relay list',
      '/relay',
      '/plugin list',
      '/server list',
      '/server add x y',
      '/trigger list',
      '/filter add f * * x',
      '/secure set pw x',
      '/script install go.py',
      '/python load x.py',
      '/key bind ctrl-a /x',
      '/join #rust',
      '/part',
      '/close',
      '/buffer close',
      '/disconnect',
      '/set weechat.look.x y',
      '/save',
      '/',
      '/toString',
      '/constructor',
    ]) {
      expect(asks(t), t).toBe(false);
    }
  });

  it('reads text as text', () => {
    expect(asks('//quit')).toBe(false);
    expect(asks('  /quit')).toBe(false);
    expect(asks('quit')).toBe(false);
    // Later lines starting with `/` are sent as text.
    expect(asks('hello\n/quit')).toBe(false);
    expect(asks('/quit\nbye all')).toBe(true);
  });

  it('marks the commands that can ask', () => {
    expect(mayAsk('quit')).toBe(true);
    expect(mayAsk('/relay')).toBe(true);
    expect(mayAsk('join')).toBe(false);
    expect(mayAsk('hasOwnProperty')).toBe(false);
  });
});

describe('commandHelp', () => {
  it("gives WeeChat's own help for its commands and its plugins', once loaded", async () => {
    expect(commandHelp('/join')).toBeNull();
    await loadCommandHelp();
    const join = commandHelp('/join');
    expect(join?.description).toBe('join a channel');
    expect(join?.args[0]).toContain('<channel1>');
    expect(commandHelp('BUFFER')?.args.length).toBeGreaterThan(3);
    expect(commandHelp('/no_such_command')).toBeNull();
    expect(commandHelp('/toString')).toBeNull();
    expect(commandHelp(null)).toBeNull();
  });

  it('has an entry, with a description and a syntax, for every command', () => {
    const all = Object.values((HELP as { commands: Record<string, { description: string; args: string[] }> }).commands);
    expect(all.length).toBeGreaterThan(100);
    for (const c of all) {
      expect(typeof c.description).toBe('string');
      expect(Array.isArray(c.args)).toBe(true);
    }
  });
});

describe('typedCommand', () => {
  it('is the first word once its arguments are being typed', () => {
    expect(typedCommand('/join #a', 8)).toBe('/join');
    expect(typedCommand('/join ', 6)).toBe('/join');
    expect(typedCommand('/join', 5)).toBeNull();
    expect(typedCommand('//join x', 8)).toBeNull();
    expect(typedCommand('hello /join x', 13)).toBeNull();
  });
});

