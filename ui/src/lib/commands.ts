// WeeChat commands typed in the message box: the word being typed (for suggestions), and the
// commands that ask before they run, and WeeChat's help for them.
import HELP from './command-help.json';

/** The command word being typed: the text up to the caret, when the text is a command
 *  (`/` but not `//`, which sends a line starting with `/`) and the caret is still in its
 *  first word. */
export function commandQuery(text: string, caret: number): string | null {
  if (!text.startsWith('/') || text.startsWith('//')) return null;
  const word = text.slice(0, caret);
  if (/\s/.test(word)) return null;
  // The caret inside the word: the part after it would be completed over.
  if (caret < text.length && !/\s/.test(text[caret])) return null;
  return word;
}

/** `text` with its first word replaced by `command` and a space; the caret goes after it. */
export function acceptCommand(text: string, command: string): { text: string; cursor: number } {
  const rest = text.replace(/^\S*/, '').replace(/^[ \t]/, '');
  const head = `${command} `;
  return { text: head + rest, cursor: head.length };
}

/** WeeChat's help for one of its commands: what it does, and its syntax (a line per form). */
export interface CommandHelp {
  name: string;
  description: string;
  args: string[];
}

/** WeeChat's own help for a command (`/join` or `join`), if it is one of WeeChat's or of its
 *  standard plugins (command-help.json, scripts/command-help.sh). Scripts' commands have none. */
export function commandHelp(command: string | null): CommandHelp | null {
  if (!command) return null;
  const name = command.replace(/^\//, '').toLowerCase();
  const entry = (HELP.commands as Record<string, { description: string; args: string[] }>)[name];
  return entry && Object.hasOwn(HELP.commands, name) ? { name, ...entry } : null;
}

/** The command whose arguments are being typed: its first word, once a space follows it. */
export function typedCommand(text: string, caret: number): string | null {
  const m = text.match(/^\/([^\s/]\S*)\s/);
  return m && !text.startsWith('//') && caret > m[1].length ? `/${m[1]}` : null;
}

/** Why a command asks before it runs. */
export interface Danger {
  /** The command as typed, `/quit`. */
  command: string;
  message: string;
}

const CUT_OFF = 'Blether is cut off from WeeChat until it is started again.';

/** What asks, by command name: the reason, or a test of the arguments giving it. A command
 *  asks when it cuts Blether off from WeeChat, cannot be undone from here, runs code on
 *  WeeChat's computer, or acts on other people or many buffers at once. */
type Rule = string | ((args: string[]) => string | null);

/** The first argument is one of `subs` (case ignored). */
const sub =
  (subs: string[], message: string): Rule =>
  (args) =>
    subs.includes((args[0] ?? '').toLowerCase()) ? message : null;

const quit = `Stops WeeChat. ${CUT_OFF}`;
const scripts = sub(['unload', 'reload'], 'Stops scripts of this language (reload starts them again, losing their state).');
const kick = 'Removes someone from the channel.';

const RULES: Record<string, Rule> = {
  quit,
  // WeeChat's default aliases of /quit.
  bye: quit,
  exit: quit,
  signoff: quit,
  upgrade: (args) => {
    const a = args.map((x) => x.toLowerCase());
    if (a.includes('-save')) return null;
    if (a.includes('-quit')) return `Saves the session and stops WeeChat. ${CUT_OFF}`;
    return 'Restarts WeeChat. Blether reconnects; over TLS the connection is dropped.';
  },
  exec: (args) => (args.length === 0 || args[0].toLowerCase() === '-list' ? null : 'Runs a shell command on the computer WeeChat runs on.'),
  relay: sub(['del', 'stop', 'restart'], 'Changes the relay Blether is connected through: it may cut Blether off.'),
  plugin: sub(['unload', 'reload'], 'Unloads plugins: without the relay plugin, Blether is cut off.'),
  python: scripts,
  perl: scripts,
  ruby: scripts,
  lua: scripts,
  tcl: scripts,
  guile: scripts,
  javascript: scripts,
  php: scripts,
  script: sub(['remove', 'unload'], 'Removes or stops scripts.'),
  unset: 'Resets options to their default values; there is no undo.',
  reload: 'Reads the configuration files again: changes not saved are lost.',
  secure: sub(['passphrase', 'del', 'decrypt'], 'Changes or deletes secured data (passwords).'),
  server: sub(['del'], 'Deletes the server and its settings.'),
  trigger: sub(['del', 'default'], 'Deletes triggers.'),
  filter: sub(['del'], 'Deletes filters.'),
  alias: sub(['del'], 'Deletes aliases.'),
  proxy: sub(['del'], 'Deletes proxies.'),
  bar: sub(['del'], 'Deletes bars.'),
  layout: sub(['del'], 'Deletes layouts.'),
  key: sub(['reset', 'resetall'], 'Resets key bindings.'),
  kick,
  k: kick,
  kickban: 'Removes someone from the channel and bans them.',
  kb: 'Removes someone from the channel and bans them.',
  ban: 'Bans someone from the channel.',
  kill: 'Disconnects someone from the IRC network.',
  die: 'Shuts the IRC server down (operators only).',
  restart: 'Restarts the IRC server (operators only).',
  squit: 'Disconnects an IRC server from the network (operators only).',
  allchan: 'Runs the command (or sends the text) in every channel.',
  allserv: 'Runs the command (or sends the text) on every server.',
  allpv: 'Runs the command (or sends the text) in every private chat.',
  allbuf: 'Runs the command (or sends the text) in every buffer.',
};

/** Why `text`, sent from the message box, asks first; null if it does not. Only its first
 *  line can be a command: a later line starting with `/` is sent as text. */
export function dangerousCommand(text: string): Danger | null {
  const line = text.split('\n', 1)[0];
  if (!line.startsWith('/') || line.startsWith('//')) return null;
  const [word, ...args] = line.slice(1).trim().split(/\s+/);
  const name = word.toLowerCase();
  const rule = Object.hasOwn(RULES, name) ? RULES[name] : undefined;
  const message = typeof rule === 'function' ? rule(args) : rule;
  return message ? { command: `/${word}`, message } : null;
}

/** Whether running `/name` alone, or with some arguments, can ask first (the suggestions mark it). */
export const mayAsk = (name: string): boolean => Object.hasOwn(RULES, name.replace(/^\//, '').toLowerCase());
