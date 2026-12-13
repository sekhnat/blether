// Reads WeeChat's generated command docs (autogen_user_commands.en.adoc) and prints, as JSON,
// each command's description and syntax: { weechat, commands: { name: { description, args } } }.
// Run by scripts/command-help.sh.
import { readFileSync } from 'node:fs';

const [file, weechat] = process.argv.slice(2);
const lines = readFileSync(file, 'utf8').split('\n');
const commands = {};
for (let i = 0; i < lines.length; i++) {
  const head = lines[i].match(/^\* `\+([^+]+)\+`: (.*)$/);
  if (!head || !lines[i - 1]?.startsWith('[[command_')) continue;
  const [, name, description] = head;
  // The block between the `----` lines: the syntax first ("/name  args", continued on
  // indented lines), then a blank line and the arguments' descriptions.
  let j = i + 1;
  while (j < lines.length && lines[j] !== '----') j++;
  const args = [];
  for (j++; j < lines.length && lines[j] !== '' && lines[j] !== '----'; j++) {
    const text = lines[j].startsWith(`/${name}`) ? lines[j].slice(name.length + 1) : lines[j];
    if (text.trim()) args.push(text.trim());
  }
  commands[name] = { description, args };
}
const sorted = Object.fromEntries(Object.keys(commands).sort().map((k) => [k, commands[k]]));
process.stdout.write(JSON.stringify({ weechat, commands: sorted }, null, 1) + '\n');
