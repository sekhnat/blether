# Blether on Android

Blether also runs on Android phones and tablets (Android 8 or later), with all of its themes
(Cyber at first). This page covers installing it and what differs from the desktop; the
[README](../README.md) and [features.md](features.md) cover the rest.

<p align="center">
  <img src="screenshots/android/chat-cyber.webp" width="200" alt="A channel in the Cyber theme on a phone, with a highlighted mention">
  <img src="screenshots/android/buffers-cyber.webp" width="200" alt="The buffer list open over the chat, with unread and highlight counts">
  <img src="screenshots/android/chat-river.webp" width="200" alt="A private chat in the River theme">
  <img src="screenshots/android/themes.webp" width="200" alt="Settings → Appearance on a phone, with every theme">
</p>

- [Installing](#installing)
- [Connections and SSH](#connections-and-ssh)
- [In the background](#in-the-background)
- [Push notifications](#push-notifications)
- [Notifications](#notifications)
- [Screen and input](#screen-and-input)
- [App lock and sharing](#app-lock-and-sharing)
- [Updates](#updates)

## Installing

Every release and the `latest-main` prerelease have `blether-<version>-arm64.apk` for phones and
`blether-<version>-x86_64.apk` for Chromebooks and emulators: open it on the device and allow the
browser or file manager to install apps when Android asks. Later versions install over it,
keeping the connections, and so does an APK built yourself with `scripts/android.sh build` (it
gets the release's version code).

[Obtainium](https://github.com/ImranR98/Obtainium) can install and update it from the GitHub
repository too: add the repository's URL, and filter the APKs with `arm64` (or `x86_64`). Turn
on prereleases to follow `latest-main`.

The files F-Droid needs are ready ([fdroid.md](fdroid.md)); Blether is not on F-Droid yet.

## Connections and SSH

**Connections:** remote relays (with a proxy if needed, such as Orbot's
`socks5h://127.0.0.1:9050`) and relays reached over SSH. The built-in WeeChat and local socket
connections are not offered.

**SSH** is built in (no `ssh` program): Blether can make a key on the phone and show its public
key to add to the server's `~/.ssh/authorized_keys`, use an imported OpenSSH private key (with
its passphrase), or sign in with a password.

- The first connection shows the server's host key fingerprint to compare with the server's own
  (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`); once confirmed it is kept with the
  connection, and a different key is refused.
- The relay's socket is given by its full path (the server does not expand `~`;
  `/eval -n ${weechat_data_dir}` in WeeChat shows what `%h` is).
- A server that refuses the key and takes no password says so, rather than asking for one.

**Changing networks** (Wi-Fi to mobile data, or back after none): Blether reconnects at once,
reopening the SSH tunnel, instead of waiting to notice the old connection is gone.

## In the background

Android pauses an app soon after it leaves the screen (from a few seconds to a minute), so
without **Stay connected in the background** (below) highlights and private messages notify
only in that moment, unless [push notifications](#push-notifications) are set up.

- After five minutes off screen Blether disconnects, and reconnects when it is opened again,
  catching up on what was missed; back sooner, it checks the connection at once and replaces it
  if it died meanwhile. With several connections open, all of them.
- Off screen it checks on the relay every two minutes instead of every 30 seconds, to wake the
  phone's radio less; over SSH that check is the only one (it goes through the tunnel, which is
  reopened when it goes unanswered).

Settings → Connection → **Stay connected in the background** (off by default) keeps the
connection instead, with a persistent notification that has a Quit button (which closes the
connection and writes the local history first); highlights and private messages then notify
while Blether is closed. With several connections open, the notification counts them
("Connected to 2 WeeChats"). If a connection fails (a changed password, the relay gone) or
Android will not keep it, a **Disconnected** notification says why (and which, with several),
with **Reconnect**. With it on:

- **Connect when the phone starts** (off by default) connects to the connections open when
  Blether last ran, in the background, without opening Blether; opening it later shows them.
  A connection that does not remember its password is not connected that way.
- **Show highlights in the connection notification** (off by default) lists the latest
  highlights and private messages in that notification too, until Blether is opened; tapping
  one opens its buffer. Its card is dark whatever the system theme, which Android allows only
  for this notification, so highlights' own notifications follow the system theme.

## Push notifications

Settings → Notifications → **Push notifications** (Android only, off by default) notify
highlights and private messages without staying connected, through
[UnifiedPush](https://unifiedpush.org). With **Stay connected in the background** on, it is not
needed.

1. Turn them on, and install a distributor such as [ntfy](https://ntfy.sh/docs/subscribe/phone/).
2. Choose it in Blether.
3. **Set up in WeeChat**, while connected. With several connections, the trigger is set up in
   each WeeChat connected, and a push wakes them all.

Off, Blether ignores pushes. Setting up adds a trigger (`blether_push_<id>`, one per phone) that
posts a fixed "wake" to the address the distributor gave, on each displayed highlight or private
message that is not your own; the push carries no message text. WeeChat saves the trigger at
once (`/save trigger`), and saves again when it is removed. If the distributor changes the
address, each WeeChat gets the new one when it next connects. It wakes Blether, which
connects for about ten seconds, notifies what arrived (unread lines, at most five per buffer,
never twice) and disconnects again.

- WeeChat's machine needs `curl` and WeeChat's `exec` plugin, and must reach the push server.
- ntfy.sh takes up to 250 pushes a day per phone; a busy WeeChat may need
  [its own ntfy server](https://docs.ntfy.sh/install/).
- **Send test** pings the phone from WeeChat and shows when the push came; **Turn off** removes
  the trigger and the registration.
- A connection that does not remember its password gets one "Open Blether to see them"
  notification instead.

## Notifications

Notifications are drawn in Cyber's style (a dark chamfered panel, the title in yellow capitals,
the persistent one with a status light), whatever the theme; sound, vibration and whether they
show at all are set in Android's settings for Blether ("Highlights and private messages",
"Connection problems").

There is one per buffer. Expanded it shows the buffer's last lines, with **Reply** (sent at
once; if Blether is not connected, tapping the notification puts the reply in the message box)
and **Mark read**. It goes once the buffer is read, in Blether, in another client or in WeeChat
(Blether checks WeeChat's unread list every minute, and soon after new lines). A notification
stays tied to its buffer when Android ends Blether in the background: tapping it, Reply and
Mark read still reach that buffer once Blether is running again.

## Screen and input

- **The message box** has two rows on a phone: your nick, a button for WeeChat's completion
  (there is no Tab key) and the attach button above; the text, across the box, beside Send below.
- **Tablets and foldables:** a window at least 720 px wide keeps the buffer list beside the chat
  (from 1000 px the member list too), as on the desktop, with the desktop's one-row message box
  (still with the completion button); the swipe that opens the list on a phone is off then.
- **Themes:** all of them, each with its own settings, except the window frame and the
  interface and message fonts. The status and navigation bars take the theme's background.
- **Text size** follows Android's font size, times Blether's own setting; the app does not zoom
  on a pinch.
- The **Back** button closes the open panel or dialog first; with nothing open it leaves Blether
  running, like the Home button.
- **Long-press** opens the menus right-click opens on the desktop, with a short vibration; it
  selects no text (the message menu has Copy message and Quote).
- **Swipe right** anywhere on the messages to open the buffer list, and left to close it
  (Settings → Sidebar; a swipe from the very edge stays Android's Back gesture).
- Settings → Cyber → Layout has **Space after the time**, **Nicks beside the time** and **Space
  before the message**, to tighten (or loosen) the time, nick and message on a narrow screen.
  With nicks beside the time, each message follows its own nick, as in a classic IRC client.

## App lock and sharing

**App lock:** Settings → Connection → **Lock Blether** (off by default): immediately, or after
one or five minutes off screen, Blether asks for your fingerprint or the phone's PIN, pattern or
password when it comes back (and when it starts), and Recents shows no picture of it. A
notification tapped or a share waits until it is open. It needs a screen lock set in Android.

**Sharing into Blether:** Share → Blether in another app asks which buffer or person it goes to.
Text goes into that buffer's message box, to edit before sending; a file (an image, or anything
else) goes to the upload sheet, as an attached file does. With uploads off it says so, with a
way to Settings → Uploads.

## Updates

Settings → About → **Check now** looks for a newer APK on the chosen channel (Releases or Main)
and offers to download it; Android installs it. With **Check for updates automatically** (off
by default) Blether looks once a day when it opens, and offers a newer version in a banner until
it is downloaded or dismissed.

On Android the files Blether keeps are in the app's private storage; see
[configuration.md](configuration.md#files).
