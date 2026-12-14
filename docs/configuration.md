# Updates, files and privacy

How Blether updates itself, where it keeps its files, and what it contacts on the network. For
an overview, see the [README](../README.md).

- [Updates](#updates)
- [Files](#files)
- [Command-line options and environment variables](#command-line-options-and-environment-variables)
- [Privacy and network access](#privacy-and-network-access)

## Updates

The AppImage and an install made by the install script update themselves: soon after Blether
starts, and every six hours, it looks for a newer version, checks its signature against the
public key in `src-tauri/tauri.conf.json` and installs it. The new version starts with the next
launch, or right away with "Restart now". The `.deb` and the Arch package are updated by the
package manager instead, and Flatpak updates a Flatpak.

Settings → About shows the version and how Blether was installed, and has:

- **Update automatically** (or `BLETHER_NO_UPDATE=1` for one run).
- **Updates from:** **Releases**, the tagged releases (the default), or **Main**, a build of
  every change pushed to `main`, as soon as it is built. Main builds are numbered after the
  release they follow (`0.4.1-main.57` comes after 0.4.0), so going back to Releases moves on at
  the next release. The install script's `--channel` sets the starting choice.
- **Check now.**

Android updates are described in [android.md](android.md#updates).

## Files

Blether stores its files in `$XDG_CONFIG_HOME/blether/` (usually `~/.config/blether/`):

| File | Contents |
|---|---|
| `settings.json` | Connection profiles and preferences |
| `custom.css` | User style sheet, used when "Use custom CSS" is on |
| `uploads.json` | Links and delete keys for uploads from the last 12 hours (the Shares list), if "Remember my uploads" is on |
| `secrets.json` | Passwords, only when no keyring is used |

Data that holds what was written is kept in `$XDG_DATA_HOME/blether/` (usually
`~/.local/share/blether/`), readable only by you:

| File | Contents |
|---|---|
| `drafts.json` | Unsent text and the last 200 sent lines per buffer, while "Keep unsent text and sent lines after a restart" is on (Settings → Messages, where **Delete saved drafts** removes it) |
| `mentions.jsonl` | Lines that mentioned you (date, buffer, nick, text), kept for 30 days while "Keep a history of mentions on this computer" is on (Settings → Notifications, where **Delete mention history** removes them) |
| `history.db` | Every message seen on the connections with "Keep a history of messages on this computer" on (SQLite; buffer, date, nick, text), kept for 90 days by default (Settings → Connection, where **Delete history** removes a connection's messages, as does deleting the connection). Created only when the history is first turned on |

On Android the same files are in the app's private storage, which other apps cannot read and
which is left out of Android's backups. Passwords, TOTP secrets and SSH keys are encrypted with
a key kept in the Android Keystore.

## Command-line options and environment variables

| Option | Effect |
|---|---|
| `--no-custom-css` or `BLETHER_NO_CUSTOM_CSS=1` | Ignore `custom.css`, for example if it hides the settings |
| `BLETHER_SECRETS=file` | Store passwords in `secrets.json` instead of the keyring |
| `BLETHER_NO_UPDATE=1` | Do not look for updates during this run |

## Privacy and network access

Blether contacts only the WeeChat relays that you configure, unless media previews or uploads
are used, WeeChat's list of scripts is shown, or it looks for updates (below).

- A remote connection with a proxy reaches its relay through it, and while it is used, link
  previews and uploads go through the same proxy (never directly, even if the proxy cannot be
  reached). With `socks5h://` or `http://` proxies, names are resolved by the proxy, so only
  links to IP addresses can be checked for private addresses here. Update checks are not proxied.
- Media previews are fetched by the application, not by the web view, with no cookies and no
  referrer. Requests to private and loopback addresses are refused, including through redirects
  and DNS. Files larger than the configured limit (10 MB by default) are not downloaded.
- Third-party players are loaded only after a click, unless "Load embedded players
  automatically" is turned on. By default, previews in messages that mention NSFW are never
  expanded automatically.
- A user style sheet cannot load remote images or fonts.
- Settings → Scripts → **Show scripts** downloads WeeChat's list of scripts from the address
  WeeChat installs scripts from (`script.scripts.url`, weechat.org by default), through the
  connection's proxy if it has one. Nothing is downloaded before that click; installing a script
  is WeeChat's own download, which it makes only once `/script enable` was given.
- Unsent text and sent lines are stored on this computer only (`drafts.json`, above). Turning
  the setting off stops writing it; deleting it is a separate button.
- Lines that mention you are kept on this computer only (`mentions.jsonl`, above), for 30 days
  by default. Turning the setting off stops writing it; deleting it is a separate button.
- With the history on this computer turned on for a connection (off by default), every message
  of that connection is kept in `history.db` (above), for 90 days by default. Turning it off
  stops writing; **Delete history** removes what is kept.
- Uploaded files are encrypted with a key that is only in the link. The upload server does not
  receive the key.
- With push notifications set up on Android, WeeChat's machine posts a fixed "wake" with no
  message text to the push server the distributor uses (ntfy.sh, or another), on each highlight
  or private message.
- The AppImage and an install made by the install script look for updates on github.com,
  unless Settings → About → Update automatically is off. On Android, github.com is contacted
  only for Settings → About → Check now, and for the download it offers.
