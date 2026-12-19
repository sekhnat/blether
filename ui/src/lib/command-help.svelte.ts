// WeeChat's help for its commands (command-help.json, from scripts/command-help.sh), loaded the
// first time it is asked for: the message box shows it once a command is typed.

/** WeeChat's help for one of its commands: what it does, and its syntax (a line per form). */
export interface CommandHelp {
  name: string;
  description: string;
  args: string[];
}

type Table = Record<string, { description: string; args: string[] }>;

let table = $state<Table | null>(null);
let loading: Promise<void> | null = null;

/** Load the help (once); settles when it is there. */
export function loadCommandHelp(): Promise<void> {
  loading ??= import('./command-help.json').then(
    (m) => {
      table = (m.default as { commands: Table }).commands;
    },
    (e) => {
      loading = null;
      throw e;
    },
  );
  return loading;
}

/** WeeChat's own help for a command (`/join` or `join`), if it is one of WeeChat's or of its
 *  standard plugins. Scripts' commands have none. `null` until the help has loaded, which
 *  asking starts: read in a `$derived`, it is asked again then. */
export function commandHelp(command: string | null): CommandHelp | null {
  if (!command) return null;
  if (!table) {
    loadCommandHelp().catch(() => {});
    return null;
  }
  const name = command.replace(/^\//, '').toLowerCase();
  return Object.hasOwn(table, name) ? { name, ...table[name] } : null;
}
