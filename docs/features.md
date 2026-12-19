# Features

Everything Blether does, in detail. For an overview, installing and setting up the relay, see
the [README](../README.md). Android's differences are in [android.md](android.md), and files,
updates and network access in [configuration.md](configuration.md).

- [Connections](#connections)
- [Managing WeeChat](#managing-weechat)
- [Chat](#chat)
- [Media and uploads](#media-and-uploads)
- [Desktop integration](#desktop-integration)
- [Themes](#themes)

## Connections

| Type | Description |
|---|---|
| Remote relay | HTTP or HTTPS, optionally under a URL path behind a reverse proxy (for example `https://example.org/weechat`). A self-signed certificate is pinned once its fingerprint is confirmed. Optionally through a SOCKS5 or HTTP proxy (`socks5h://127.0.0.1:9050` for Tor), which link previews and uploads then use too. |
| SSH | Tunnels through the system `ssh`, so the SSH agent, `~/.ssh/config` and `ProxyJump` apply. The tunnel is re-established if it drops. |
| Local socket | Connects to an existing `unix.api` relay. |
| Built-in WeeChat | Blether sets up `weechat-headless` as a systemd user service on a private UNIX socket. WeeChat keeps running when Blether is closed. The service is sandboxed: WeeChat can write in its own directory (`~/.local/share/blether/weechat`) and nowhere else, so a WeeChat script that writes elsewhere does not work under it. (Where user services cannot use mount namespaces, as on Ubuntu 24.04, which restricts unprivileged user namespaces, the sandbox keeps its other limits and the file system stays writable.) On the first connection Blether offers to set up an IRC network (Libera Chat, OFTC, hackint, Snoonet, Rizon or any other, with a NickServ or SASL password kept in WeeChat's secure data), also later from Settings → Networks. Settings → Connection runs the service (see [the built-in WeeChat](#the-built-in-weechat)). |

### Several at once

Any number of connections can be open together, for example two relays and the built-in WeeChat.
Connect from the connection screen (the profile at the top of the buffer list); the ones
already open stay connected.

- The buffer list has a section per connection, with its name and its state, which folds
  away. Its menu (click the name) has **Disconnect** and, while waiting to reconnect,
  **Reconnect now**. A connection that needs something (a password, a certificate to trust)
  shows **Sign in** there, and the other connections stay usable meanwhile. One just started
  from the connection screen shows its question there at once.
- The top of the buffer list counts the connections ("2 connections · 2 connected"). The top
  bar, the status line and Settings → Connection show the connection of the buffer being read.
- The Ctrl+K switcher, the Mentions view and search results name the connection of each buffer.
  Search in "All buffers" covers the current buffer's connection; **All connections** covers every
  one.
- Pinned buffers, notification and preview overrides, watched nicks, drafts, mentions and the
  history stay per connection, even for buffers of the same name in two WeeChats.
- The connections open when Blether quits are connected again on launch. **Disconnect** closes one
  for good: it is not connected on the next launch.
- With proxies, link previews and uploads go through the proxy of an open connection that has
  one.

### Signing in

Authentication supports PBKDF2, SHA-512/256 and plain passwords, and TOTP two-factor codes,
either entered by hand or generated from a stored secret. Passwords are stored in the desktop
keyring (Secret Service, such as KWallet or GNOME Keyring), or are not stored at all if
"Remember password" is turned off for the profile.

### WeeChat's secured data

When WeeChat started without its `/secure` passphrase (as `weechat-headless` always does,
unless `WEECHAT_PASSPHRASE` or `sec.crypt.passphrase_command` gives it), the passwords it keeps
there stay encrypted. Blether reads WeeChat's notice about it, or, when the core buffer no
longer holds it, asks WeeChat once per connection with a `/secure decrypt` that cannot succeed
(it leaves one line in WeeChat's core buffer; not done while Blether is off screen on Android).
It then asks for the passphrase and decrypts.

- With **Remember it**, the passphrase is kept in the keyring (on Android, encrypted with a key
  in the Keystore) and used without asking; the connection's settings can forget it.
- IRC servers that connected before the data was decrypted need `/reconnect`.
- If the relay's own password is kept in the secured data (`${sec.data.…}`, as the built-in
  WeeChat sets it up), WeeChat refuses every client while the data is encrypted, and Blether cannot
  connect to decrypt it: give WeeChat its passphrase another way, or keep the relay password
  outside `/secure`.

### Connection status

Settings → Connection shows the connected WeeChat's version, the relay API version, the round
trip of the last keepalive ping and the scripts loaded in WeeChat (managed in Settings →
Scripts). While Blether waits to
reconnect, **Reconnect now** tries at once. When WeeChat restarts (`/upgrade`) or is stopped
(`/quit`), the status says so instead of showing only a countdown.

### History on this computer

Per connection, off by default (Settings → Connection, or offered when setting up IRC on the
built-in WeeChat): every message Blether sees is also kept in `history.db`, for 90 days by default.
With it:

- while WeeChat cannot be reached, the buffers and their last messages are shown under an
  "Offline · history from this computer" note;
- scrolling up continues past what WeeChat still holds, and search covers those older messages;
- after a time away, the messages since the last visit are fetched (as far back as WeeChat holds
  them) and marked "While you were away".

### Export and import

Settings → Connection → **Export…** writes the connections, pinned buffers, per-buffer settings,
watched nicks and preferences to a file, to keep or to move to another computer; passwords,
TOTP secrets, SSH passphrases, WeeChat's `/secure` passphrase and the Up1 API key are never in
it. **Import…** adds the connections that are not here and asks, for each one that is, whether
to replace it; the preferences are replaced only when asked (the Up1 API key saved here stays
only if the file names the same Up1 server). It shows where each connection
goes. An SSH connection with options that run commands on this computer or open it to the
server (`ProxyCommand`, `LocalCommand`, `Match`, `Include`, agent and port forwarding) is
imported only if you accept those options.

## Managing WeeChat

Settings has a section for each part of a connected WeeChat, for every kind of connection (a
remote relay, SSH, a local socket or the built-in WeeChat). With several connected, each section
first asks which WeeChat it changes. Everything goes through WeeChat's own commands, as if typed.

### Networks

Settings → **Networks** lists WeeChat's IRC networks (`irc.server.*`): their addresses, nick,
sign-in, channels and whether they are connected (live).

- **Connect** and **Disconnect**.
- **Edit…** opens the network's form filled in (server, port, TLS, nick, channels, connecting
  when WeeChat starts, channel logs). Its sign-in stays as it is unless another is chosen (a
  NickServ or SASL password goes to WeeChat's secure data). Saving reconnects the network, and
  the channels added are joined once it is back (WeeChat itself would join them only on its next
  start).
- **Remove** (asks first) disconnects and deletes the network, with the passwords Blether kept
  for it in WeeChat's secure data; its buffers close.
- **Add a network…**: Libera Chat, OFTC, hackint, Snoonet, Rizon or any server.
- **Account…** (while connected): sign in to NickServ (`IDENTIFY`, with an account name if it
  is not the nick), register the nick used now (`REGISTER`, with an email address where the
  network wants one), take back your nick from an old connection (`GHOST`), each with NickServ's
  answer; and **Reconnect and check**, which reconnects the network and says whether its SASL
  account and password were accepted.
- **Reconnect all** reconnects every network (`/reconnect -all`).

### Joining channels

The **+** beside a connected network in the buffer list (or **Join…** in Settings → Networks)
joins a channel by name, with its key if it has one; the channel opens when joined. **Show the
channels of …** asks the server for its channel list (WeeChat's `/list`, which takes a few
seconds on big networks) and lists the 300 biggest, with their users and topic, searched by
words in the name or topic; a click joins. WeeChat's list buffer is closed with the dialog.

### Channel settings

**Channel settings…** in a channel's menu in the buffer list (or the gear in its header; on a
phone, its header's More menu) opens its settings, all through WeeChat's commands in the
channel's buffer:

- the **topic**, changed or removed;
- the **modes**: invite only, moderated, no messages from outside, only operators change the
  topic, secret, and the **key** and **limit** (read from the server's answer to `/mode`), each
  set or removed;
- **Join when … connects**: the channel in the network's list of channels to join (`/autojoin`);
- **Invite** someone;
- the lists of **bans**, **exceptions** and **invite exceptions**, asked of the server when shown,
  each entry with who set it and when, and **Remove**; **Add** puts a mask on the list shown.

When you are not an operator there, it says so: the server refuses most changes. WeeChat sends
one message to the server every few seconds at most, so a list can take a moment.

### WeeChat options

Settings → **WeeChat options** searches every option of WeeChat (those of `/set` and `/fset`) by
words in its name. Each has a control for its kind: a switch, a list of its values, a number or
a text field; options that follow another (a network's, which follow `irc.server_default`) say
so. A change is saved in WeeChat at once (`/save`). **Reset** sets an option back to its default,
and **?** shows WeeChat's help for it (its description, values and default; WeeChat prints it in
its core buffer, as `/help` does).

At the top, **WeeChat's files**: **Save now** writes every option to WeeChat's files (`/save`),
**Read again…** reads them again after asking (`/reload`: what was changed in WeeChat and not
saved is lost), and **Save when WeeChat quits** (`weechat.look.save_config_on_exit`). WeeChat does
not tell clients whether it has unsaved changes; Blether saves its own at once.

### Scripts

Settings → **Scripts** lists the scripts loaded (Reload, Unload, Remove) and those installed but
not loaded (Load, Remove). Until WeeChat may download scripts (`/script enable`, off by default),
**Allow downloads** turns it on. Then **Show scripts** lists WeeChat's repository (downloaded by
Blether from the address WeeChat installs from, weechat.org by default, through the connection's
proxy if it has one), searched by name, description or tag, popular ones first; **Install**
has WeeChat install and load one. Scripts run inside WeeChat with its rights: install only those
you trust.

### Filters

Settings → **Filters** lists WeeChat's filters (`/filter`), which hide lines by their tags or
text in some buffers, in WeeChat and in every client, with what each one hides.

- Each filter has a switch, **Edit…** (its name, buffers, tags and text) and **Delete** (asks
  first).
- **Add a filter…**: the buffers (`*`, a network's `irc.libera.*`, a channel, `!` to leave one
  out), the tags of the lines (`irc_join,irc_part`) and their text (a regular expression; `!`
  first for lines that do not match). Ready-made ones hide the joins, parts and quits of people
  who did not speak lately (WeeChat's smart filter), every join, part and quit, or nick changes.
- **Filtering** turns every filter off and on again (`/filter toggle`).

Changes are saved in WeeChat at once, and the lines Blether already shows follow them.

### Ignores

Settings → **Ignores** lists the nicks and hosts WeeChat hides (`/ignore`), as they were typed
(`spam*`, `*!*@example.org`) or as a regular expression, and where: everywhere, on a network, or
in a channel of it. **Stop ignoring** deletes one; the form ignores a nick, a mask with `*`
wildcards or a regular expression, everywhere or on one network and channel. **Ignore…** in a
nick's menu adds one too, and **Ignored people…** opens this list.

### Aliases

Settings → **Aliases** lists WeeChat's aliases (`/alias`), commands of one's own such as `/j`
for `/join`, searched by name or command. **Add an alias…** and **Edit…** take its name, what it
runs (`$1`, `$*` for its arguments, `;` between several commands), with WeeChat's help for that
command, and how Tab completes its arguments; **Delete** asks first; **Restore** adds back
WeeChat's default aliases that were deleted (`/alias missing`).

### Triggers

Settings → **Triggers** lists WeeChat's triggers (`/trigger`), which run commands or change text
when something happens, each with what sets it off, its conditions and what it runs.

- A switch, **Restart** (hooked again: a timer starts over), **Edit…** and **Delete** (asks
  first).
- **Add a trigger…**: its name, what sets it off (a line shown, a signal, a command run, a new
  command, a timer, an option changed…) and that kind's arguments, its conditions, the text it
  changes, the commands it runs, what WeeChat does next (carry on, stop there, an error) and
  what happens to it after it runs (kept, switched off, deleted). It is created off and switched
  on once filled in, so it never runs half set up.
- WeeChat's own triggers that were deleted can be restored.
- **Open the monitor** shows WeeChat's trigger monitor buffer (`/trigger monitor`), where each
  trigger is shown as it runs.

### Plugins

Settings → **Plugins** lists WeeChat's plugins (`/plugin`), loaded or not, with what each does:
**Load**, **Unload** and **Reload**, and **At start**, whether WeeChat loads it when it starts
(`weechat.plugin.autoload`). Unloading IRC (every network disconnects), aliases, triggers (among
them those that hide passwords as you type) or scripts asks first; reloading the relay asks too
(Blether connects again), and the relay cannot be unloaded: Blether talks to WeeChat through it.
When a plugin cannot be loaded (a scripting language missing on the system), Blether says so.

### Secured data

Settings → **Secured data** manages WeeChat's secured data (`/secure`), the passwords and other
secrets options use as `${sec.data.name}`. Blether shows their names, never their values.

- **Add** a name and its value; **Replace…** a value; **Where used?** names the options that use
  one; **Delete** asks first, naming those options (they get an empty value).
- **Passphrase**: whether one encrypts the data on disk (without one, `sec.conf` holds it as
  plain text), **Set a passphrase…**, **Change…** or **Remove**. WeeChat needs it each time it
  starts: with **Blether remembers it**, Blether keeps it (as with
  [Remember it](#weechats-secured-data)) and gives it to WeeChat when it waits for it.
- **Passphrase command**: instead, a command WeeChat runs when it starts to get the passphrase
  (`sec.crypt.passphrase_command`).

### Relay

Settings → **Relay** manages WeeChat's relay, which Blether and other clients connect to, on
every kind of connection:

- **Ports and sockets**, with their protocol (api for Blether and Glowing Bear, weechat for
  weechat-android and Lith, IRC through one of WeeChat's networks) and TLS. **Add…** a port or a
  UNIX socket; **Remove** asks first. The one Blether is connected through is marked and cannot
  be removed.
- **Password**: **Change…** asks first. Blether changes its own copy for the connection first
  (in the keyring, or for the session when it does not remember it), so it gets in again when it
  reconnects; a password kept in WeeChat's secured data stays there.
- **Two-factor codes (TOTP)**: turned on with a new secret, which Blether keeps to make its own
  codes, and shows to add to an authenticator app for other clients; turned off, Blether forgets
  it.
- **Addresses let in** (`relay.network.allowed_ips`): a regular expression; when the clients
  connected now would no longer get in, it asks first.
- **TLS**: the certificate and key file, and **Reload** after it is renewed
  (`/relay tlscertkey`).
- The clients **connected now**, with their address and protocol.

### Proxies

Settings → **Proxies** manages WeeChat's proxies (`/proxy`), which its IRC networks can connect
through (Tor, an HTTP proxy at work): SOCKS5, SOCKS4 or HTTP, with an address, port, IPv6 use, a
username and a password (kept in WeeChat's secured data, and kept as it is when a proxy is edited
without typing a new one). **Delete** asks first, naming the networks that use it. Under
**Networks**, each network connects through a proxy, none, or as every network
(`irc.server_default.proxy`), from its next connection. Blether's own connection to WeeChat has
its proxy in the connection's settings.

### Logs

Settings → **Logs** manages the logs WeeChat writes on the computer it runs on (its logger
plugin): **Keep logs** for every buffer (`logger.file.auto_log`); **how much**, per buffer, network
or plugin, from nothing to everything (`logger.level.*`), set, changed or removed; and the files:
their folder, names, time format, the size at which they are rotated and whether rotated files are
compressed. **Logging…** in a buffer's menu opens it for that buffer. For the built-in WeeChat,
**Open the folder** shows its logs in the file manager.

### The built-in WeeChat

Settings → Connection shows the built-in WeeChat's service: running or stopped and since when,
the version installed and the one running, and its folder.

- **Restart** is WeeChat's `/upgrade` while Blether is connected (WeeChat runs the version
  installed now and keeps its IRC connections), else systemd's restart. After the system's
  WeeChat package is updated, **Restart into …** offers it.
- **Stop** disconnects Blether from it first (else Blether would start it again to reconnect);
  **Start** runs it and connects again.
- **Start it when I log in** turns the systemd user service's start at login on or off.
- **Show log**: the service's last 200 lines of the journal (`journalctl --user -u
  blether-weechat`).

## Chat

### Buffers

- Buffer list grouped by server, with unread, private-message and highlight counts.
- Pinned buffers, an unread-only view and a filter field in the sidebar.
- Optionally, buffers with a highlight or private message lifted into a Highlights section under
  Mentions until read and left.
- **Split view:** Ctrl+click a buffer in the list (or "Open beside" in its menu) to show it
  beside the current one, on a window at least 1200 px wide. Each pane has its own header,
  messages and message box; clicking or typing in one makes it the current buffer, and both are
  read while shown. A pane's × closes it.
- Buffers hidden in WeeChat (`/buffer hide`) can be hidden and unhidden from the buffer menu,
  and optionally listed in a Hidden section; "Unhide all" is in the ⋯ menu.
- Quick start with many buffers: the last 300 lines of the first 25 buffers, the pinned ones, the
  one to reopen and those with mentions or private messages come with the connection; the others
  load when first shown.
- Read state can be kept in sync with WeeChat, or kept local to Blether.

### Mentions, saved messages and search

- A **Mentions** view (at the top of the buffer list, from the top bar's mention count, or Ctrl+K)
  listing every line that mentioned you, and the private messages of the last day, grouped by
  buffer; a click opens the buffer at that line, loading older lines if needed. Mentions are
  kept on this computer for 30 days (can be turned off or deleted in Settings → Notifications).
- **Saved messages:** "Save" in a message's menu keeps it, on this computer, until unsaved; the
  Mentions view's **Saved** tab (or Ctrl+K → "Saved messages") lists them, and a click opens the
  buffer at the message.
- **Message search** (the magnifier in a buffer's header, or Ctrl+K → "Search messages") in the
  buffer shown or in every buffer, by words, nick, date or only mentions of you. It covers every
  line WeeChat still holds (by default 4096 per buffer), not only those loaded, and, with the
  history on this computer, older ones too; a result opens its buffer at that line.
- **Find in the buffer** (Ctrl+F, Ctrl+K → "Find in this buffer", or a buffer's menu, which
  is how Android offers it): finds a word in the lines loaded, highlights every match in place
  and shows "2 of 7"; Enter goes to the older match, Shift+Enter to the newer one, and Escape
  closes it. **Search older messages** hands the word to message search.
- **Words that mention you**, besides your nick, in Settings → Notifications: WeeChat's own
  list (`weechat.look.highlight`), so every client follows it.

### People

- A **watch list**: "Watch" in a nick's menu stars the nick in member lists and notifies when it
  joins a channel (several channels at once make one notification); optionally also when it
  says something anywhere or leaves IRC (Settings → Notifications, where the list is kept).
- Nick list grouped by channel mode. Clicking (or tapping) a member opens a private chat with
  them and switches to it; with "Clicking a member opens a private chat" off, a click mentions
  them instead.
- **Away:** "Set away…" in the ⋯ menu above the buffer list (or Ctrl+K) puts `/away -all ` in the
  message box to say why; while away, the connection line says so (and the top bar, in themes
  that have one), and "I'm back" ends it on every server.

### Messages

- WeeChat and mIRC colours, links, day separators and a read marker.
- Joins, parts and quits collapsed into a single line.
- Lines hidden by WeeChat's filters (`/filter`) are hidden here too. A `/filter` sent from Blether
  applies to the lines already shown at once (WeeChat tells clients nothing when filters change);
  for filters changed elsewhere, Ctrl+K → "Reapply WeeChat filters". With "Hide lines filtered by
  WeeChat" off (Settings → Messages), filtered lines show dimmed.
- Scrollback that loads older lines as you scroll.
- Optional channel links, colour swatches for hex colour codes, and rendering of LaTeX maths.

### Menus

Right-click menus, all running WeeChat commands:

- **buffers:** pin, copy the name, channel settings (IRC channels), logging, notifications here
  (as in settings, every message, or never), clear the messages, close (leaving an IRC channel);
- **nicks** (in the member list, or a nick or avatar in a message): mention, message, whois,
  op/deop, voice/devoice, kick or kick and ban with a reason, ignore, and the list of
  ignored people (Settings → Ignores);
- **messages:** copy the message, the selection or its link, quote it in the input, and save it.

Leaving, clearing, kicking and ignoring ask first.

### The message box

- Message input with WeeChat's own Tab completion, input history and a draft kept per buffer;
  drafts and the last 200 sent lines of each buffer are kept across restarts (can be turned off).
- **Command suggestions:** typing a `/command` lists WeeChat's commands that match, above the
  message box (↑ and ↓ move, Tab or a click takes one, Escape hides the list). Commands that cut
  Blether off from WeeChat (`/quit`, `/upgrade`, `/relay stop`, `/plugin unload`…), cannot be
  undone (`/unset`, `/reload`, `/server del`, `/secure del`…), run code on WeeChat's computer
  (`/exec`) or act on other people or many buffers (`/kick`, `/ban`, `/allchan`…) ask before
  they run; their harmless forms (`/upgrade -save`, `/relay list`…) do not. The list marks the
  commands that can ask. Under it, WeeChat's own help for the command selected says what it does
  and shows its syntax, and stays while its arguments are typed (Escape hides it).
- **Emoji:** typing `:` and a few letters (`:thumbsu`) suggests emoji in the same list as
  commands; on the desktop, the smiley button opens a picker with search, groups and the ones
  used last.
- **Formatting and colours** (IRC buffers): Ctrl+B, Ctrl+I and Ctrl+U make the selection
  bold, italic or underlined (or, with nothing selected, what is typed next); the formatting
  button next to the message box adds strikethrough, reverse, the 16 IRC colours for the text or
  its background, and plain text again. These are WeeChat's own input codes (Ctrl+C then b, i,
  _… in WeeChat); the message box shows them as small marks at most, and a preview above it
  shows the message as it will be sent. WeeChat sends them only while
  `irc.network.colors_send` is on (the default).
- Pasting or sending text that IRC would get as more than 5 separate messages (one per line)
  asks first: send them all, or keep the text in the message box. The number of lines is set in
  Settings → Messages; 0 never asks.

### WeeChat's own buffers

- WeeChat's tool buffers (`/fset`, `/script`…) show their keys as buttons that do what the key
  does in WeeChat.
- Optionally, what is typed in WeeChat's own interface shows under the message box, to copy here.

## Media and uploads

Both features are optional and can be turned off in Settings.

- **Media previews** for images, audio, video, GitHub Gists, Pastebin, share.riseup.net links
  and players from Spotify, SoundCloud, Mixcloud, Streamable, TikTok, asciinema and Google Maps.
  YouTube links show the video's thumbnail and open in the browser. By default a preview is
  loaded only when clicked. Previews can be switched on or off per buffer, and each provider can
  be disabled.
- **File uploads** to share.riseup.net or another [Up1](https://github.com/Upload/Up1) server
  (over `https://`, or `http://` on this computer only: the server's API key would go in the
  clear). Files are encrypted before they leave the computer, and uploads expire after 12 hours. Files
  can be pasted, dropped onto the window or attached with the paperclip button. Image location
  and camera metadata are removed before upload. Pasted text longer than 15 lines or 10 KB can
  be uploaded the same way and sent as a link (Settings → Uploads; 0 never offers it).
  Uploads are off by default.
- A **Shares** list (the ⋯ menu above the buffer list, Ctrl+K, or Settings → Uploads) of the
  files uploaded in the last 12 hours, while "Remember my uploads" is on: each one's link and
  delete link, to copy or open, when it expires, and **Delete now**, which deletes it from the
  server through the same proxy.

## Desktop integration

- Freedesktop notifications for highlights and private messages, with **Open** (also a click on
  the notification) and **Mark read** where the desktop shows notification buttons. A buffer can
  be muted (no notification or sound; its unread counts stay) or notify on every message, from
  its menu in the buffer list.
- Optional notification sound: the desktop sound theme or a custom file. Do-not-disturb is
  respected.
- Tray icon with an unread and highlight badge, and an optional unread count in the window title;
  its menu has **Mark all as read**.
- Optionally keeps running in the tray when the window is closed.
- Optionally starts when you log in, hidden in the tray or with its window (Settings →
  Connection; an entry in `~/.config/autostart`).
- Cozy or compact layout, configurable interface and message fonts, and a user style sheet that
  is reloaded on every change.
- Opens `irc://` and `ircs://` links (`irc://irc.libera.chat/#weechat`): the channel is
  selected if open, otherwise joined on the connected server with that address, or on a server
  you choose. The package, the install script and the `.deb`/`.rpm` register Blether for these
  links; an AppImage does so only when integrated into the menu (for example by AppImageLauncher).

## Themes

Settings → Appearance offers System, Light and Dark, plus Cyber, River, Constellation, Console,
Threads, Riso, Abyss, Concrete and Ember. Each of the eight looks has four accent colours, and
Blether remembers the accent chosen for each theme. Cyber and the eight looks bring their own
fonts, so they look the same on any system.

**Animations** (Settings → Appearance) follows the system's "reduce motion" setting by default,
or can be turned always off or always on. Screen readers are told about new mentions, private
messages and lines arriving in the buffer shown, but not about joins, parts or other events.

Each theme also has a settings section of its own (Settings → Appearance → "<theme> settings"),
remembered per theme:

- **Look:** the accent, a texture over the window (scanlines, paper grain, halftone, film
  grain…), the top bar with mentions, the connection and a clock, and a built-in window frame
  that puts minimize, maximize and close in that bar.
- **Text size:** everything from 50% to 300%, then each region (top bar, buffer list, header,
  messages, composer, members, quick switch, dialogs) and the parts within it, such as nicks,
  timestamps or badges.
- **Layout:** the width of the buffer and member lists, the nick column in IRC-style layouts,
  and the spacing between rows.

<p align="center"><img src="screenshots/theme-settings.webp" width="640" alt="River's own section in Settings: accent, texture, top bar, window frame and text sizes"></p>

The screenshots show a conversation staged on a local IRC server; see
[Testing](development.md#testing) to take them again.
