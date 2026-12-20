# Changelog

What changed in each release of Blether, newest first. Each release's section is also its
release notes on GitHub. The format follows [Keep a Changelog](https://keepachangelog.com/), and
versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.26.5] - 2026-12-20

### Changed

- Accessibility: the page may be zoomed on the desktop, as WCAG asks (on Android, where a pinch
  would zoom the whole app, text follows Android's font size as before). Shift+Tab in the
  message box moves the focus back, out of it, instead of completing a nick.
- Accessibility: dialogs are announced as modal, Tab and Shift+Tab stay inside the one on top,
  and the focus goes back where it was when it closes.
- Accessibility, for screen readers and the keyboard: the quick switcher is read as a field with
  a list of choices, the arrows naming the one chosen; the buffer shown is marked current in the
  sidebar; the full topic opens from the keyboard too; the Mentions and Saved tabs show their
  list as a tab panel; buttons shown as an icon only have a name; and in the Classic IRC layout,
  a line with no nick (a join, a server's notice) is no longer a button.
- Dialogs and drawers close on a click beside them, and on Escape, the same way in every one.
- Faint text is easier to read: at least 4.5:1 against its background in the light and dark
  themes and in Cyber (buffer numbers, counts and times included), as WCAG asks.

### Fixed

- Android: notifications and the background connection's messages could reach Android out of
  order, so a notification cancelled right after it was posted could stay, and a cleared
  "Disconnected" could come back. They are now sent one at a time, in order.
- Android: a buffer set to notify every message, below the first 25, was not notified of the
  messages it got while Blether was disconnected (a push, or back from the background). Such a
  buffer's lines now come with the sync whenever it has new messages.
- Android: a push no longer leaves a failed connection as it was (it only pinged it, with no
  connection to ping): it connects it again. A push waits only for the connections it makes,
  and a connection closed by hand meanwhile is not connected again when Blether comes back.
  Coming back on screen while Blether disconnects after five minutes away keeps the
  connections not yet closed, and reconnects those that were.
- Android: Quit, from the connection notification, writes the local history even when a
  WeeChat stops answering (the connections close side by side, for at most 3 s, then the
  history is written), and saves settings changed just before. A reply from a notification
  ends within its 8 s, including marking its buffer read.
- Push notifications: WeeChat saves the push trigger as soon as it is set up or removed
  (`/save trigger`), so a WeeChat that ends without saving its settings keeps it. When the
  distributor changes the push address, a WeeChat not connected then gets the new address
  when it next connects; before, it kept pinging the old one.

## [0.26.4] - 2026-12-20

Not published: its release checks failed. Its changes are in 0.26.5.

## [0.26.3] - 2026-12-20

### Fixed

- Scrolling back into the local history skipped lines written in the same millisecond as the
  oldest one shown (a burst of joins, a paste). Each page now goes on from the exact date and
  line of the one before it.
- A history file left from before 0.25 whose clean-up failed (another program holding the
  file) was read anyway, with the `/secure` values and `no_log` lines the clean-up removes. It
  is not read until the clean-up has been done, which is tried again at the next start.
- A history file written by a newer Blether is left alone instead of opened.
- Turning the local history off while scrolled back into it made scrolling up fail with "not
  connected" instead of asking WeeChat.
- Removing a connection's history is all or nothing; a history folder or file made before
  they were private is made private when opened; a retention of billions of days no longer
  crashes the trim.
- Deleting an upload early reported success when the server (or a proxy in front of it)
  answered with an HTTP error; the upload stayed online and was forgotten.
- Pressing Upload twice quickly could upload the file twice. Cancel now works while a file is
  uploading and stops the upload; the file can be uploaded again from its sheet after a
  failure.
- A file whose name and type were too long was uploaded in a form no one could open. It is
  refused before uploading now, and the size limits of encrypting and uploading agree.
- An Up1 server address with a query, a fragment, a password or no http(s):// is refused when
  uploading instead of making broken links. Links and decryption accept the same seeds.
- An `uploads.json` that could not be read was written over by the next upload, losing its
  delete keys; it is moved aside (`uploads.json.bad-…`) now.
- A relay that accepted the connection and then said nothing (a stuck proxy, a stopped
  WeeChat) held the connection up for good: connecting now gives up after 30 seconds, and
  sending after 30.
- While a keepalive ping waited for its answer (up to 15 seconds), nothing else was done:
  disconnecting, "Reconnect now" and the network changing waited for it. They take effect at
  once now.
- The network changing while connecting starts a new attempt at once, and the waits between
  failed attempts start again from the shortest. The waits are now partly random, so clients
  that lost the same relay do not all come back at the same instant.
- A request given up on (a page closed, a search cancelled) no longer stays waiting for its
  answer.
- WeeChat's HTTP answers are read as RFC 9112 says: chunked encoding over Content-Length, a
  malformed Content-Length refused, interim (1xx) answers skipped, and more than 64 headers
  read (a proxy's).
- Where the system's CA certificates cannot be found, the ones bundled with Blether are used
  (as on Android), instead of refusing every certificate.
- A row printed between others in a free buffer (fset, /list, /script) sent the whole buffer to
  the page again; it sends that row alone now (500 rows among 2,000: 287 ms to 1.2 ms).
- Scrolling back in a buffer holds at most 20,000 lines; past that, older lines are not loaded,
  instead of memory growing without limit. Free buffers stay within their 4,000 lines too.
- Scrolling up after lines from the local history were shown asked WeeChat for nothing new
  and said there were more; WeeChat's older lines now go between them, and a page that brings
  nothing older ends the scrolling.
- A nick group removed (a channel's mode groups on some servers) left its subgroups and their
  nicks in the list.
- A free buffer loaded while some of its rows were being redrawn showed the old rows.
- With read-state sync off, a buffer closed, or turned free, kept its read line, and a closed
  buffer still counted as being read.
- A search longer than the snippet shown (a pasted sentence) was found but not highlighted.
- Saving a connection checks the TOTP secret before writing anything, and forgets a password
  or secret only once the settings are saved; if they cannot be, the secrets are as before.
- Marking a buffer read tells WeeChat even when Blether had no count for it (its lines came
  while it was being read), so WeeChat's hotlist no longer keeps it for a while.
- A saved `/secure` passphrase WeeChat did not answer in time is tried again at the next lock,
  instead of the prompt.
- A channel's key and limit are read by the server's own modes (its `CHANMODES`): with a
  mode taking a value that Blether did not know, they were read wrong.
- Behind a reverse proxy with several `api` ports, Blether cannot tell which one it uses, and
  no longer offers to remove any of them. Deleting an ignore tells when WeeChat's list changed
  meanwhile and another went.
- Settings from the first versions with credentials in a relay URL (`user:pass@host`) get
  their port on migrating; a migration that cannot be saved is logged. No randomness from the
  system is an error, not a crash.
- Desktop alerts: a burst of them no longer gives every notification buttons, nor starts a
  thread each when the notification server stops answering; a few sounds at most play at
  once; do-not-disturb is asked over one session-bus connection.
- The built-in WeeChat's start time was off by the time the computer spent suspended.
- A gist or pastebin link without an id is not previewed (it asked the site's index).
- A connection disconnected and connected again at once (Disconnect, then Save and connect)
  could stay disconnected without a word: the connect went to the connection still closing.
  It now waits for the close, then connects.
- Several connections: a channel link clicked in a buffer opens in that buffer's connection; a
  channel joined from one connection while another sent a join of the same name opens the
  right one; the view lost when a connection drops is restored only for the latest loss; a
  pin, a watched nick or a notification and preview override that cannot be saved is put
  back (and the error shown); mentions, saved lines and drafts arriving after their
  connection closed are dropped; "Unhide all" shows the hidden buffers of every connection.
- Connections screen: a certificate checked, a password asked or a code typed belongs to its
  own profile, not to whichever is shown; trusting a host key or a certificate that fails says
  so; removing a profile asks first and tells when it fails; an SSH port outside 1–65535 is
  refused.
- Scrolling back through lines fetched from WeeChat: the older lines were taken for new ones,
  which drew hundreds more rows (past the 600 the timeline keeps to), moved the view off its
  line and added them to the "new" count below. Only lines after the newest are new now.
- A message sent before its draft was kept came back as the draft after the window was
  hidden; a cancelled paste upload no longer puts its text back once the message box changed;
  the message box is left alone once gone (a buffer closed under it).
- The Settings dialog no longer undoes changes made elsewhere while it is open (a shortcut
  changing the text size, quick settings on Android): only the settings edited in the
  dialog are saved, and the others it shows follow.
- A preview's audio or video loaded after the preview was gone was kept in memory.
- "Yesterday" is by the calendar: on the day after a change to daylight saving time, early in
  the morning, the day before was shown as a weekday.
- Mentions: two lines with the same key (no date, a repeated id) no longer break the list;
  switching between Mentions and Saved starts at the newest.
- Math and emoji that failed to load (a missing file, offline) are tried again later instead
  of never.

### Changed

- The page's title has the same unread count as the window's, "(N) buffer — Blether".
- The top bar's count reads "N unread for you": unread highlights and private messages, as
  the tray counts them.

## [0.26.2] - 2026-12-20

### Fixed

- Searching every buffer failed as a whole when WeeChat did not give one buffer's lines, or
  when one connection could not be searched. The others are searched now, and the results say
  how many buffers could not be searched in full.
- With previews off in Settings but turned on in one buffer, a preview there failed with
  "previews are off here": the page did not say which connection the buffer was on.

### Changed

- Long messages full of links and channel names are read about fifteen times faster (a 64 KB
  line of 500 links and 500 channels: 6 ms to 0.4 ms), so a flood of them no longer slows the
  connection.
- A netsplit in a big channel is taken in at once: members joining, changing or leaving are
  found by their id instead of searched for (1,500 of 2,000 members quitting: 1.8 ms to
  0.07 ms; 5,000 joining: 4.3 ms to 1.7 ms).
- Up1 uploads and previews take less memory: a file is encrypted and decrypted where it is,
  instead of in new copies (an upload holds two copies of the file at most, a preview one), and
  a file whose header never ends is refused after its first 4 KB.
- What Blether keeps in memory stays bounded in sessions that last for weeks. Files offered for
  upload and never confirmed are let go after 15 minutes (10 files and 512 MB at most). The
  mention history forgets old entries once a day, not only at start. The list of WeeChat's
  scripts is kept for the last four repository addresses, not just one. On Android, SSH keys
  made in the connection form and never saved are let go. A download (a preview, the script
  list, an upload's answer) stops at its size limit before it is copied, and is given up after
  5 minutes. Listing the installed fonts gives up after 5 seconds.
- Search is several times quicker: 20,000 lines are made ready in 1 ms instead of 19 ms and
  searched in 1 ms instead of 12 ms (text that is all ASCII, most of IRC, is compared as
  bytes). The local history is read a page at a time, newest first, only as far back as the
  results go, instead of a buffer's whole history at once. On Android, the lines kept for search
  are let go when Blether goes to the background.
- WeeChat's answers are read in one pass, straight into what they hold, instead of into a JSON
  tree first: the answer to a sync of 200 buffers (5 MB) is read in 22 ms instead of 36 ms,
  without the tree's memory, and each new line a little quicker.
- What WeeChat sends and Blether has not taken in yet is bounded. Past 32,768 events
  waiting, the connection is made again and synced, instead of the backlog growing without
  limit. Lines waiting to be written to the local history stop at 8,192 writes; past that
  they are let go, and the next sync writes them again. After connecting, the buffer shown is
  marked read in the background, so events, and a disconnect, are not held up behind
  WeeChat's answer.
- The local history is read through a connection of its own, which reads while lines are being
  written, trimmed or the file compacted: a page of older lines read during a trim of 500,000
  lines took up to 120 ms and now takes under 1 ms.
- The preview size limit is held at 200 MB even when the settings file says more, as the page
  already did. Audio and video are not handed over once previews are turned off.

## [0.26.1] - 2026-12-20

### Fixed

- Settings that read WeeChat's answer to a command (filters, ignores, an option's help, channel
  keys and lists, NickServ, the sign-in test, secured data) could time out, or read another
  command's output, when two were asked at once or other lines were printed meanwhile. They now
  take turns, and are read as soon as WeeChat answers instead of on a timer.
- A connection closed while it was still starting (its password being read from the keyring)
  could go on connecting out of sight. Disconnecting while an SSH tunnel was opening waited
  for ssh to give up and could leave "Connecting" shown; it now stops at once. A sign-in given
  up by an earlier attempt could end the connection that replaced it.
- Switching to a buffer that was still loading and straight back could mark it read in
  WeeChat, or move the read marker of the buffer shown, after the switch.
- Android: when the network changed while Blether's own SSH tunnel was being reopened, the
  attempt on the old network ran to its end before trying again.
- In the light scheme, red text (Clear and Close in a buffer's menu, and other actions that
  remove something) was a little too faint to read easily on menus and hovered rows.

### Changed

- Saving settings, drafts, saved messages and the upload list, and unlocking an SSH key with
  its passphrase, no longer run on the threads that carry connections and the window, so a slow
  disk or a passphrase-protected key no longer holds them up.
- Blether's page is a quarter smaller (3.4 MB to 2.5 MB) and starts with less to read: the
  older formats of the formula fonts are left out (every supported WebView reads WOFF2), and the
  themes other than the default, Settings and the command help are loaded when first used.
  Android now carries all eleven themes this way.
- Big channels stay quick. Reading far back draws at most 600 messages at once (the newest go
  while out of view, and come back on the way down), and a channel with more than 300 members
  draws only those near the view of its list. Times are formatted, days found and saved messages
  looked up without redoing the work for every message at each update, and the sidebar and the
  Mentions view are no longer rebuilt for each message that arrives.
- Drafts typed in the last second before Blether is closed (or put away by Android) are kept.

## [0.26.0] - 2026-12-19

Not published: its release checks failed. Its changes are in 0.26.1.

## [0.25.10] - 2026-12-19

### Fixed

- Android: tapping Reconnect in the "Disconnected" notification while Blether was stopping its
  background connection could crash Blether. If Android does not let Blether reconnect from the
  background, the notification now says to open Blether instead of nothing happening.
- Android: a notification shown before Blether's process ended (as Android does in the
  background) could open, Reply to or mark read another buffer once Blether started again with
  several connections, and tapping it opened Blether where it was rather than at its buffer.
  Notifications now name their connection and WeeChat's own buffer, and open their buffer
  however Blether was started. A connection's sync clears only its own notifications, those of
  an earlier run too. Notifications left by 0.25.9 are cleared by the first sync.
- A WeeChat too old for Blether was said to need 4.4 or newer; Blether needs 4.10 or newer
  (relay api 0.6), and now says so, as do the README and the F-Droid description.

## [0.25.9] - 2026-12-19

### Fixed

- A link followed by many closing parentheses, which anyone in a channel can send, froze
  Blether: a line of 64 KB took 38 seconds to show. It is now shown at once.
- Local history: lines whose writing failed (the file held by another program for more than
  5 seconds, or a full disk) were dropped. They are kept and written once the file is free.
  Deleted lines (those past the days kept, or of a connection removed) are overwritten on disk.
- With several connections, a notification of a connection that was closed could open, mark
  read or Reply to the buffer of another connection that took its number. A buffer's number is
  now never given to another while Blether runs, and the last connection left keeps the closed
  one's notifications rather than clearing them.
- An upload's link went to the buffer shown when the upload finished, not the one it was made
  in: switching buffers while a file uploaded sent the link to (or put it in the message box
  of) the wrong channel. It now goes to its own buffer, into its message box if it is not shown.
- Without a keyring, a `secrets.json` that could not be read was taken as empty, and the next
  secret saved replaced all the others. One that cannot be parsed is now moved aside, as
  `secrets.json.bad-<time>`, and one that cannot be read is left alone.
- Android: the "Stay connected" service ended Blether when it was stopped before Android had
  started it (a connection that failed at once). It now starts, then stops.
- Importing settings with their preferences did not purge the history when the file kept it
  for fewer days, nor forget upload history when the file turned it off.
- Importing preferences that name another Up1 server kept the API key saved here, which went
  to that server with the next upload. The key now stays only for the same server, and an
  upload with a key goes over `https://` (or `http://` to this computer) only.

## [0.25.8] - 2026-12-19

### Fixed

- Android: a push notification arriving just as Blether was opened (or Blether opened just as
  a push woke it) could start a second connection to WeeChat beside the window's. Both
  stayed connected until Blether ended, so every mention was kept twice in the history and
  could be notified twice. The window now always takes the connection a push started, and a
  push no longer starts one once the window has its own.

## [0.25.7] - 2026-12-19

### Fixed

- Mentions still did not open for some: a mention kept twice in the history gave two rows
  the same key, and the view stopped before it was shown. A row is now shown once, and the
  history drops entries written twice (the file is put right when it is next read).
- The Mentions view on a phone: the count and how long mentions are kept go on a line under
  the tabs, beside Clear history, rather than squeezed into a narrow column.
- Ignores added or deleted one after the other could be listed out of order, or the wrong
  one deleted: Blether now waits until WeeChat has made each change.

### Changed

- Errors the page does not catch are written to Blether's log (`adb logcat -s blether` on
  Android), so that a problem like the one above can be found without a debug build.

## [0.25.6] - 2026-12-19

### Fixed

- Android: Mentions in the buffer list did nothing on a phone. The Mentions view opened
  behind the buffer list, which stayed open; it now closes, and the Mentions view has the
  Buffers button to open it again.
- The message box could stay tall and empty after a time in the tray. Fitted to its text
  while it was narrow, the placeholder wrapped into many lines, and nothing fitted it again
  until the next key. It is now fitted again whenever its width changes or the window is shown.
- "Set up your IRC" could keep waiting with the network already connected, when the server
  answered before the setup had finished. The server buffer is now shown either way.
- WeeChat options: a switch turned on and then reset at once could stay ticked with the
  option off. It now always shows WeeChat's answer to the latest change.

## [0.25.5] - 2026-12-18

### Security

- The page may now ask the system to open only links with the schemes a message link can
  have (`https`, `http`, `ftp`, `irc`, `ircs`, `gemini`, `mailto`). Before, only the page
  itself checked the scheme.
- The list of WeeChat scripts is downloaded from the address WeeChat gives
  (`script.scripts.url`) only when that address is public, as link previews are, and is
  refused past 8 MB (32 MB unpacked) instead of being read whole. A list too large to unpack
  is no longer kept cut short. Answers from an Up1 server and Android's update check are
  limited too.
- Link previews no longer reach addresses that tunnel to any IPv4 address (6to4, Teredo) or
  other IPv6 addresses outside the global unicast range: only those count as public now.
- Without `$XDG_RUNTIME_DIR`, the SSH tunnel's sockets went to `/tmp/blether-user`, the
  same for every user, and the directory was not always made private. It is now
  `/tmp/blether-<uid>`, kept to its owner (0700), and refused if another user made it first.
- Importing settings shows where each connection goes. An SSH connection whose options run
  commands on this computer or open it to the server (`ProxyCommand`, `LocalCommand`,
  `Match`, `Include`, `ForwardAgent`, forwardings and the like) is shown with those options
  and left out unless you tick to accept them.
- Without a keyring, the connection form now says that a password or TOTP secret saved there
  goes unencrypted to `~/.config/blether/secrets.json`, as the SSH and `/secure` pop-ups
  already did.

### Fixed

- `irc://`, `ircs://`, `gemini://` and `ftp://` links in messages open again: the system
  refused them, and clicking did nothing.
- A new relay password or TOTP set from Settings that WeeChat refused no longer stays in use:
  the previous one is kept, and a TOTP that was not turned on is no longer shown as on.
- Secrets saved at the same moment without a keyring (in `secrets.json`) could lose one of
  them or damage the file, and a settings change could be undone by an older copy written a
  moment later. Each file is now written by one writer at a time, through a temporary file of
  its own.
- An upload deleted from the list while another one finished could come back in the list.
  A failed upload now also waits the 5 seconds between uploads before the next try.
- A mistyped relay password, typed when Blether asked for it, replaced the saved one that
  worked. A typed password is now saved only once WeeChat accepts it.
- Editing a connection no longer moves it to the end of the connection list until Blether
  restarts.
- A line that could not be sent no longer stays among the sent lines brought back with Up.
- Opening a mention or search result and then switching buffers before it was found no
  longer loads older lines of the buffer switched to.
- Moving a slider in Settings no longer writes the settings file at every step: the change
  applies at once and is saved when the slider stops (and before Blether quits).
- A message or status change arriving at the moment the window (re)opened its page could be
  missed until the next change.
- An internal error in one part of Blether no longer makes later actions that touch the
  same state fail until a restart.
- Reconnecting an SSH connection (after saving it, for example) could fail with
  "Permission denied" instead of asking for the password or key passphrase.
- Android: a file shared into Blether from another app could not be uploaded ("This file
  was not chosen in Blether").
- Android: a channel's name in the buffer header was cut short in the River, Abyss, Concrete
  and Cyber themes once the channel settings button came. On a phone's width the header now
  keeps Search and Members; Pin, Channel settings and the media previews choice are in its
  More (⋯) menu.
- In the dark theme, text on the purple accent (Send, the Latest button, primary buttons) and
  on red (the mentions count, highlight badges, Delete buttons) was too faint to read easily.
  It is now dark.
- In the light theme, WeeChat's light cyan (its colour for nicks, and the logo in the core
  buffer) and light green were too faint on white. Both are darker.

## [0.25.4] - 2026-12-18

### Fixed

- Android: Blether showed "Blether could not start" the first time it opened after updating
  to 0.25.3 with a large local history (it started on the next try). The one-time clean-up of
  the history no longer holds up starting, and the page waits until Blether is ready.

## [0.25.3] - 2026-12-18

### Security

- With the local history on, the values shown in WeeChat's `/secure` buffer (its decrypted
  secrets, once shown with alt-v) were written to the history database like any other line.
  Lines of free buffers (`/secure`, fset, `/list`, `/script`) are no longer kept, nor are lines
  WeeChat's own logger skips (`no_log`). A history written by an older version forgets them
  once when it is opened, with the freed space overwritten and the file compacted.

### Fixed

- A line dated in year 10000 or later (an IRC server's `@time`, a script) no longer stops
  Blether from connecting: the date could not be read, which failed the whole sync on every
  reconnect. Such dates are shown as the last day of year 9999. A line dated in the future no
  longer delays the notifications of messages missed while disconnected.
- Rows a free buffer redraws in place (moving the selection in `/list`, fset or `/script`) now
  show their new text. Rows WeeChat clears, which it says nothing about, are cleared shortly
  after, or when the buffer is shown again.
- A buffer that turns from formatted to free, or back, no longer keeps its old lines and drops
  the new ones.
- Free buffers are synced with the same number of lines as the others: a `/list` buffer of
  thousands of channels came whole.
- Buffer numbers follow WeeChat after a buffer closes (WeeChat lowers the numbers of those
  after it without saying so).
- The relay plugin's own buffers (`relay.list`, the raw buffer, `/remote` buffers) are no longer
  listed: WeeChat never sends a client any update about them, so they showed frozen, counted
  unread lines, and stayed after they were closed.

## [0.25.2] - 2026-12-17

### Fixed

- Blether no longer stays on **Connecting…** for good when the buffer it opens is a free one,
  such as WeeChat's `/secure` buffer (`core.secured_data`). Its blank lines have no date, so the
  same day separator was listed twice, and the page stopped updating: the connection was up
  behind it. Lines without a date, or older than the line before, no longer start a day, and
  no two rows of a buffer share a key.

## [0.25.1] - 2026-12-17

### Fixed

- A connection attempt that failed or was given up during its sync no longer stays open in
  the background. Each one kept receiving WeeChat's events and counted against the relay's
  `relay.network.max_clients` (5 by default), so after a few of them the relay turned every
  new connection away, Blether's and other clients' alike, until Blether quit. A closed
  connection now also leaves at once: WeeChat does not answer the close, so it stayed open.

## [0.25.0] - 2026-12-15

### Added

- Settings → Sidebar → **Move buffers that mention you to the top** (off by default): buffers
  with a highlight or a private message are listed in a **Highlights** section right under
  Mentions, with their server named. One you open stays there while you read it, and goes back
  under its server once you open another buffer.

## [0.24.1] - 2026-12-15

### Security

- The relay's answer to the handshake must be a password hash Blether offered: over `ws://` or
  `http://`, a relay (or someone in between) can no longer make Blether send the password as it
  is. A relay asking for more PBKDF2 iterations than WeeChat allows (1 000 000) is refused, and
  the hash is computed off the async runtime.
- A relay whose certificate changed since it was trusted gets its own warning, **Certificate
  changed**, with the fingerprint trusted before and the one presented now; **Replace and
  connect** waits until you tick that you compared them. Before, it was the same one-click
  dialog as a first connection. A certificate that is expired or issued for another name says so.
- Trusting a certificate or an SSH host key only accepts the one the server just presented.
- With **Remove location and camera data** on, an image whose data cannot be removed (one that
  does not parse, or a HEIC, AVIF or TIFF photo) is no longer uploaded as it is: the upload sheet
  says why. Before, it went out unchanged while the sheet said the data was removed.
- `settings.json` is readable only by you (0600), and Blether's configuration folder is narrowed
  to 0700 if it was open to others.
- Release builds ignore `BLETHER_MEDIA_ALLOW`, which let media previews reach loopback addresses
  for the end-to-end tests; only builds with the `test-hooks` feature read it.
- Blether reads or writes a file for the page (an upload, a settings import or export, an SSH key)
  only if you chose it in Blether's file dialog or dropped it on the window in the last ten
  minutes.

### Changed

- Faster with long buffers: a burst of new lines (backlog after a reconnection) is added in one
  step instead of copying the buffer's lines once per line. Typing in WeeChat's own terminal no
  longer re-reads the buffer's title or writes the local history at every key.
- A connection the relay dropped fails what is asked of it at once, instead of after a minute.

## [0.24.0] - 2026-12-15

### Added

- Settings → **Filters**: WeeChat's filters, each with a switch, Edit and Delete; add one by
  buffer, tags and text, or a ready-made one (WeeChat's smart filter for joins and parts, every
  join, part and quit, nick changes); filtering turned off and on. The lines shown follow at once.
- Settings → **Ignores**: who WeeChat ignores, as typed and where (everywhere, a network, a
  channel), with **Stop ignoring**; ignore a nick, a mask or a regular expression. A nick's menu
  opens it (**Ignored people…**) instead of printing `/ignore list`.
- **Channel settings** (a channel's menu in the buffer list, or the gear in its header): the
  topic, the modes (invite only, moderated, no messages from outside, topic by operators,
  secret), the key and the limit, joining it when the network connects, inviting someone, and the
  lists of bans, exceptions and invite exceptions with Remove and Add.
- Settings → Networks → **Account…**: sign in to NickServ, register the nick, take back your nick
  (`GHOST`), with NickServ's answer; **Reconnect and check** says whether the network's SASL
  account and password are accepted. **Reconnect all** reconnects every network.
- Settings → **Aliases**: WeeChat's aliases, searched; add or edit one (its name, what it runs,
  with the command's help, its completion), delete one, restore WeeChat's defaults.
- Settings → **Triggers**: WeeChat's triggers with a switch, Restart, Edit and Delete; add one
  (what sets it off and its arguments, conditions, text changed, commands, what happens next);
  WeeChat's own triggers restored; the trigger monitor opened.
- Settings → **Plugins**: WeeChat's plugins, loaded or not, with Load, Unload, Reload and whether
  WeeChat loads each when it starts; those whose unloading cuts something off ask first.
- Settings → **Secured data**: the names of WeeChat's secured data (never their values), added,
  replaced, deleted (naming the options that use one); the passphrase set, changed or removed,
  and kept by Blether to give WeeChat when it starts; the passphrase command.
- Settings → **Relay**: the relay's ports and sockets (added, removed; never Blether's own), its
  password (Blether's own copy changed first, so it gets in again), TOTP (Blether keeps the new
  secret and shows it for other clients), the addresses let in (asking before shutting out the
  clients connected now), the TLS certificate and its reload, and the clients connected now.
- Settings → **Proxies**: WeeChat's proxies for its IRC networks (SOCKS5, SOCKS4, HTTP, with a
  password kept in its secured data), added, edited, deleted, and chosen per network.
- Settings → WeeChat options: WeeChat's files saved now, read again (asked first), and whether
  WeeChat saves them when it quits.
- Settings → **Logs**: whether WeeChat keeps logs, how much per buffer, network or plugin
  (**Logging…** in a buffer's menu), the files' folder, names, time format and rotation; the
  built-in WeeChat's log folder opened.

### Fixed

- A channel's modes in its header now follow changes (WeeChat's `buffer_modes_changed`).
- Settings → Networks no longer shows the keys of the channels a network joins.

## [0.21.0] - 2026-12-14

### Added

- Several connections at once: connect to more WeeChats (relays, SSH, a local socket and the
  built-in WeeChat) and the ones open stay connected. The buffer list has a section per connection,
  with its state, a menu to disconnect it, and **Sign in** when it needs a password or a
  certificate confirmed, while the others stay usable. The switcher, Mentions and search name
  each buffer's connection; search covers the current connection, or every one with **All
  connections**. Pins, overrides, watched nicks, drafts, mentions and the history stay per
  connection. The connections open on quitting come back on launch.
- Android: with several connections, the background notification counts them, a push wakes
  them all, and a connection that fails is named in the **Disconnected** notification.
- Settings → **Networks**: the IRC networks of a connected WeeChat, connected or not, with
  Connect, Disconnect, Join, Edit (the network's form filled in, its sign-in kept unless
  changed; channels added are joined once it reconnects), Remove (with the passwords Blether
  kept for it) and Add a network. For every kind of connection.
- Joining channels: the **+** beside a network in the buffer list joins a channel by name (with
  its key), or picks one from the network's channel list (`/list`), searched by name or topic.
- Settings → **WeeChat options**: every WeeChat option, searched by name, with a control for its
  kind, Reset, and WeeChat's help for it; saved in WeeChat at once.
- Settings → **Scripts**: the scripts loaded or installed (Reload, Unload, Load, Remove), and
  WeeChat's repository to install from, once WeeChat may download scripts.
- The built-in WeeChat's service in Settings → Connection: running since when, the version
  installed and the one running, Start, Stop, Restart (`/upgrade`, keeping IRC connected;
  offered after WeeChat is updated), start at login, and its log.

### Changed

- "This computer" is now called **Built-in WeeChat**. Its IRC setup moved from Settings →
  Connection to Settings → Networks.
- Connecting to another profile no longer closes the connection open: disconnect it from its
  section of the buffer list, or from the connection screen.

## [0.19.2] - 2026-12-13

### Fixed

- Android: "Space after the time", "Space before the message" and "Nicks beside the time"
  (Settings → the theme's settings → Layout) work in every theme with the Classic IRC layout,
  and in Console and Concrete, as they did in Cyber; before, they changed nothing there (Riso,
  for one).
- Android: Riso's and Ember's buffer header fits a phone, so a short name such as `#blether`
  is no longer cut short. Riso's messages keep most of the row, with narrower margins.
- Android: Constellation's pulse bar shows the open buffer's chip in full on a phone (the
  brand no longer takes the width of a buffer list that is a drawer there).

## [0.19.1] - 2026-12-13

### Fixed

- Settings fit a phone and a narrow window: nothing is cut off on the right any more (the
  app lock, the notification checkboxes, "days"). When a control does not fit beside its label,
  it moves under it instead of squeezing the label to a word a line. The theme cards are three
  across on a phone, with each name inside its card.

## [0.19.0] - 2026-12-13

### Added

- Formatting and colours in the message box, on the desktop and Android (IRC buffers): bold,
  italic and underline with Ctrl+B, Ctrl+I and Ctrl+U on a selection, and a formatting button
  for strikethrough, reverse, the 16 IRC colours for the text or its background, and plain text
  again. They are WeeChat's own input codes, sent as WeeChat sends them; a preview above the box
  shows the message as it will look.
- WeeChat's secured data (`/secure`) left encrypted, because WeeChat started without its
  passphrase (as `weechat-headless` always does): Blether notices and asks for the passphrase,
  then runs `/secure decrypt`. It can remember the passphrase (keyring, or Android's Keystore)
  and decrypt without asking next time; editing the connection forgets it.

## [0.18.0] - 2026-12-13

### Added

- Android: Share → Blether from other apps. Blether asks which buffer it goes to; text goes
  into its message box, a file to the upload sheet.
- Android: every theme, not only Cyber, with the status and navigation bars in the theme's
  background.
- Split view on the desktop: Ctrl+click a buffer (or "Open beside" in its menu) to show two
  buffers side by side, each with its own message box; both are read while shown.
- Find in the buffer (Ctrl+F, or a buffer's menu): matches in the loaded lines highlighted in
  place, stepped through with Enter and Shift+Enter, and handed to message search for older ones.
- Linux builds for aarch64 (64-bit ARM): AppImage, `.deb` and `blether-aarch64.tar.gz`, which
  the install script picks on such machines and installs update from.
- An AUR package (`packaging/aur/blether-bin`), a Flatpak manifest (`packaging/flatpak`) and
  AppStream metadata, installed with the `.deb` too, for software centres.
- Android tablets and foldables: on a wide screen, the buffer list beside the chat and the
  desktop's one-row message box.
- Android: an app lock (Settings → Connection → Lock Blether): the fingerprint or the phone's PIN
  opens Blether again, immediately or after one or five minutes off screen, and Recents shows no
  picture of it.
- Android: push notifications without staying connected (Settings → Notifications, off by
  default), through a UnifiedPush distributor such as ntfy. A WeeChat trigger, set up from
  Blether, pings the phone on each highlight or private message, with no message text; Blether
  connects briefly, notifies what arrived and disconnects again.
- Android: Check for updates automatically (Settings → About, off by default): once a day, a
  newer version is offered in a banner. The F-Droid listing and build recipe are prepared.

### Fixed

- Android: a notification replied to from the shade no longer stays after the reply is sent
  (Android could handle its last update after its removal).
- Joins, parts, quits and nick changes in a private chat no longer notify (the watch list's own
  join and leave alerts are unchanged).
- Android: highlights and private messages that arrive while Blether is reconnecting off screen
  are notified once it is back, as they would have been live (at most five per buffer, unread
  ones only, never twice).

## [0.17.0] - 2026-12-13

### Added

- Command help: under the command suggestions, WeeChat's own help for the command selected
  (what it does and its syntax), also while its arguments are typed.
- Words that mention you (WeeChat's `weechat.look.highlight`), in Settings → Notifications.
- Away: set from the ⋯ menu or Ctrl+K, shown while away, and ended with "I'm back".
- Saved messages: "Save" in a message's menu, listed in the Mentions view's Saved tab.
- Emoji: `:shortcode` suggestions as they are typed, and a picker on the desktop.
- Animations, in Settings → Appearance: as the system says (the default), always off, or
  always on. With the system's "reduce motion" on, Blether's animations and blinking stop.
- Screen readers hear new mentions and private messages, and the lines arriving in the buffer
  shown; joins, parts and other events are not read out.

### Fixed

- Faint text (timestamps, hints, events) has enough contrast to read, and the topic and each
  message are exposed to screen readers as text and articles rather than as buttons.

## [0.16.0] - 2026-12-13

### Added

- The licence: Blether is free software under the GNU General Public License, version 3 or later.
- This changelog, and `scripts/release.sh`, which makes a release from it.
- `ARCHITECTURE.md` and `CONTRIBUTING.md`.

### Changed

- Scrolling far back loads older lines in pages that double (400, 800, 1600, up to 3200 lines),
  reaching the start of a long buffer in fewer, smaller requests.
- Message search keeps the lines it fetched in a compact form, within 32 MiB, and forgets the
  buffers searched longest ago beyond that.
- Disconnecting forgets the connection at once, and a connection waiting for an SSH password
  no longer holds up Reconnect now or a network change.
- Android: Settings says that without "Stay connected in the background", Android pauses
  Blether soon after it leaves the screen, so nothing notifies until it is opened again.

### Fixed

- Text typed while a message is being sent is no longer erased when the send completes.
- A line event older than the newest line held no longer appears out of order.

## [0.15.2] - 2026-12-13

### Changed

- Android: the message box has two rows: your nick, @ and Attach above; the text, across the
  box, beside Send below.
- A new README, with the icon; development notes moved to `docs/development.md`.

### Fixed

- Android: a long press opens the menu without also starting a text selection that spread
  into the menu.
- The message box no longer shows a scrollbar when its text fits.

## [0.15.1] - 2026-12-12

### Fixed

- Android: the message box's @ and Attach sit side by side above Send.
- Mark all read: a count no longer comes back when WeeChat's unread list was checked while the
  read was still being sent.

## [0.15.0] - 2026-12-12

### Added

- Command suggestions: typing a `/command` lists WeeChat's matching commands above the message
  box. Commands that cut Blether off from WeeChat, cannot be undone, run code on WeeChat's
  computer or act on other people or many buffers ask before they run.
- A new icon, on the desktop and on Android.

### Changed

- Android: @ and Attach sit above Send in the message box.
- Android: the app no longer zooms on a pinch.
- The managed WeeChat ("This computer") runs as a hardened systemd user service, and starts
  where user services cannot use namespaces (as on Ubuntu 24.04).
- Queued events reach the page as one update, and the buffer being read causes no hotlist
  traffic.

### Fixed

- "WeeChat restarting" no longer stays shown after `/upgrade -save`.
- A hotlist check no longer brings back counts that were just read.
- Timeline rows keep their identity across updates.
- Links are opened only with a safe scheme; `secrets.json` is written atomically; HTTP requests
  refuse line breaks and bound the response.

## [0.14.0] - 2026-12-12

### Added

- Android notifications list a buffer's last lines, with Reply and Mark read, and go once the
  buffer is read in Blether, another client or WeeChat.
- Android: with "Stay connected in the background", a failed connection is told in a
  "Disconnected" notification with Reconnect; Quit writes the local history first.
- Android: text follows the system font size; a long press vibrates.
- An x86_64 APK, for Chromebooks and emulators.

### Changed

- Android: off screen the relay is checked every 2 minutes instead of 30 seconds; without
  "Stay connected", Blether disconnects after 5 minutes off screen instead of 1, and checks the
  connection at once when it is back.
- Android: the SSH tunnel relies on the relay's ping instead of its own keepalive.
- Android: Back closes what is open, then leaves Blether running.

[Unreleased]: https://github.com/sekhnat/blether/compare/v0.26.5...HEAD
[0.26.5]: https://github.com/sekhnat/blether/compare/v0.26.4...v0.26.5
[0.26.4]: https://github.com/sekhnat/blether/compare/v0.26.3...v0.26.4
[0.26.3]: https://github.com/sekhnat/blether/compare/v0.26.2...v0.26.3
[0.26.2]: https://github.com/sekhnat/blether/compare/v0.26.1...v0.26.2
[0.26.1]: https://github.com/sekhnat/blether/compare/v0.25.10...v0.26.1
[0.26.0]: https://github.com/sekhnat/blether/compare/v0.25.10...v0.26.0
[0.25.10]: https://github.com/sekhnat/blether/compare/v0.25.9...v0.25.10
[0.25.9]: https://github.com/sekhnat/blether/compare/v0.25.8...v0.25.9
[0.25.8]: https://github.com/sekhnat/blether/compare/v0.25.7...v0.25.8
[0.25.7]: https://github.com/sekhnat/blether/compare/v0.25.6...v0.25.7
[0.25.6]: https://github.com/sekhnat/blether/compare/v0.25.5...v0.25.6
[0.25.5]: https://github.com/sekhnat/blether/compare/v0.25.4...v0.25.5
[0.25.4]: https://github.com/sekhnat/blether/compare/v0.25.3...v0.25.4
[0.25.3]: https://github.com/sekhnat/blether/compare/v0.25.2...v0.25.3
[0.25.2]: https://github.com/sekhnat/blether/compare/v0.25.1...v0.25.2
[0.25.1]: https://github.com/sekhnat/blether/compare/v0.25.0...v0.25.1
[0.25.0]: https://github.com/sekhnat/blether/compare/v0.24.1...v0.25.0
[0.24.1]: https://github.com/sekhnat/blether/compare/v0.24.0...v0.24.1
[0.24.0]: https://github.com/sekhnat/blether/compare/v0.21.0...v0.24.0
[0.21.0]: https://github.com/sekhnat/blether/compare/v0.19.2...v0.21.0
[0.19.2]: https://github.com/sekhnat/blether/compare/v0.19.1...v0.19.2
[0.19.1]: https://github.com/sekhnat/blether/compare/v0.19.0...v0.19.1
[0.19.0]: https://github.com/sekhnat/blether/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/sekhnat/blether/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/sekhnat/blether/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/sekhnat/blether/compare/v0.15.2...v0.16.0
[0.15.2]: https://github.com/sekhnat/blether/compare/v0.15.1...v0.15.2
[0.15.1]: https://github.com/sekhnat/blether/compare/v0.15.0...v0.15.1
[0.15.0]: https://github.com/sekhnat/blether/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/sekhnat/blether/compare/v0.13.1...v0.14.0
