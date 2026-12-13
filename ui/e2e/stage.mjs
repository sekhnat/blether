// The conversation the README screenshots show, staged over real IRC on the dev relay
// (scripts/dev-relay.sh) by a few plain IRC clients, for screenshots.mjs (desktop) and
// android-screenshots.mjs.
import { writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { join } from 'node:path';

const RUN = join(process.env.XDG_RUNTIME_DIR ?? '/tmp', 'blether-dev');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** A WeeChat command or message in a buffer of the main WeeChat (the app's), through its FIFO. */
export const weechat = (buffer, line) => writeFileSync(join(RUN, 'main', 'fifo'), `${buffer} *${line}\n`);

/** A plain IRC client on the dev server (ergo, 127.0.0.1:16667). */
function ircClient(nick) {
  const sock = connect(16667, '127.0.0.1');
  let buf = '';
  const ready = new Promise((resolveReady, reject) => {
    sock.on('error', reject);
    sock.on('data', (d) => {
      buf += d;
      let i;
      while ((i = buf.indexOf('\r\n')) >= 0) {
        const line = buf.slice(0, i);
        buf = buf.slice(i + 2);
        if (line.startsWith('PING')) sock.write(`PONG${line.slice(4)}\r\n`);
        if (/^\S+ 001 /.test(line)) resolveReady();
        if (/^\S+ 433 /.test(line)) reject(new Error(`nick ${nick} is taken`));
      }
    });
  });
  sock.write(`NICK ${nick}\r\nUSER ${nick} 0 * :${nick}\r\n`);
  return {
    ready,
    raw: (l) => sock.write(`${l}\r\n`),
    say: (target, text) => sock.write(`PRIVMSG ${target} :${text}\r\n`),
    act: (target, text) => sock.write(`PRIVMSG ${target} :\x01ACTION ${text}\x01\r\n`),
    quit: () => sock.end('QUIT :bye\r\n'),
  };
}

const PEOPLE = ['mara', 'theo', 'ines', 'kofi', 'lena', 'ravi'];

/** The people in the channels, with their modes and the topic; #blether is then cleared, so
 *  it shows only the conversation. Returns the crowd, for the other steps and quitCrowd(). */
export async function stageCrowd() {
  const crowd = Object.fromEntries(PEOPLE.map((n) => [n, ircClient(n)]));
  try {
    await Promise.all(Object.values(crowd).map((c) => c.ready));
  } catch (e) {
    quitCrowd(crowd);
    throw e;
  }
  // WeeChat's anti-flood would send the app user's lines one per 2 s, after everyone else's.
  weechat('irc.server.ergo', '/set irc.server.ergo.anti_flood 0');
  weechat('irc.server.ergo', '/join #design');
  for (const c of Object.values(crowd)) c.raw('JOIN #blether,#weechat,#design');
  await sleep(800);
  weechat('irc.server.ergo', '/mode #blether +oo mara ravi');
  weechat('irc.server.ergo', '/mode #blether +vv theo ines');
  weechat('irc.server.ergo', '/topic #blether A desktop client for WeeChat · release notes in the wiki · https://weechat.org');
  await sleep(1500);
  // Only the conversation in #blether: the joins, modes and topic change go (the topic stays).
  weechat('irc.ergo.#blether', '/buffer clear');
  await sleep(300);
  return crowd;
}

/** The conversation in #blether (to send while the app shows it, so it is read). */
export async function stageConversation(crowd) {
  const { mara, theo, ines, kofi, lena } = crowd;
  const me = (text) => weechat('irc.ergo.#blether', text);
  // Short enough to fit the view in every theme, so nothing floats over a cut-off first line.
  const lines = [
    () => theo.say('#blether', 'morning! did 0.3 land for everyone?'),
    () => mara.say('#blether', 'yep, the AppImage updated itself overnight'),
    () => ines.say('#blether', 'Ember is lovely for reading late, the warm palette really helps'),
    () => lena.say('#blether', 'is there a way to keep a half-written message when I switch buffers?'),
    () => me('drafts stay in their own buffer until you send them'),
    () => ines.act('#blether', 'switches to Riso to see the halftone sidebar'),
    () => kofi.say('#blether', 'CI is \x0303green\x03 on every target, \x02nice\x02'),
    () => mara.say('#blether', 'blether: could you post the release notes when you have a minute?'),
    () => me('sure, after lunch'),
    () => theo.say('#blether', 'thanks! the theme picker is a great touch'),
  ];
  for (const l of lines) {
    l();
    await sleep(350);
  }
}

/** Activity in the other buffers: unread lines, a highlight and a private message. */
export function stageActivity(crowd) {
  const { theo, kofi, lena, ravi } = crowd;
  kofi.say('#weechat', 'weechat 4.10.5 is out, mostly relay fixes');
  ravi.say('#weechat', 'blether: the api relay handles reconnects much better now');
  lena.say('#design', 'new icon sketches are up for review');
  lena.say('#design', 'feedback welcome before Friday');
  theo.say('blether', 'got a minute later? want to show you something');
}

export function quitCrowd(crowd) {
  for (const c of Object.values(crowd)) c.quit();
}
