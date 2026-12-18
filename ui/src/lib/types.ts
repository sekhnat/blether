// The page's types: those Rust sends come from generated.ts (made from the Rust types by
// src-tauri/examples/ui_contract.rs and ui/scripts/gen-types.mjs); the rest are the page's own.

import type { ThemeId } from './looks';

// The types Rust sends are generated from its own (generated.ts); these are the page's.
export type {
  Alias,
  Away,
  Backend,
  Channel,
  ChannelInfo,
  ChannelList,
  Network,
  OptionHelp,
  OptionKind,
  OptionValue,
  RepoScript,
  Scripts,
  SignInResult,
  Trigger,
  Triggers,
  Filter,
  Filters,
  Ignore,
  ListEntry,
  BufferHit,
  BufferKey,
  BufferMeta,
  BufferSnapshot,
  Completion,
  ConnState,
  ConnectionInfo,
  Delta,
  DropReason,
  Hotlist,
  IrcLink,
  LineView,
  MediaMode,
  Mention,
  NickGroupView,
  NickView,
  Nicklist,
  NotifyOverride,
  Plugin,
  Plugins,
  Prefs,
  Problem,
  CertProblem,
  Profile,
  Proxies,
  Relay,
  WeechatProxy,
  RelayClient,
  RelayPort,
  Script,
  SecuredData,
  SearchResults,
  Settings,
  SoundMode,
  Span,
  SecurePrompt,
  SshPrompt,
  SshPromptKind,
  Status,
  Target,
  Tuning,
  UiEvent,
  PageEvent,
  UploadTarget,
  Version,
} from './generated';
import type { BufferHit } from './generated';

/** A message search hit (src-tauri `BufferHit`). */
export type SearchHit = BufferHit;

export const ATTR = {
  BOLD: 1,
  REVERSE: 2,
  ITALIC: 4,
  UNDERLINE: 8,
  BLINK: 16,
  DIM: 32,
  EMPHASIS: 64,
  STRIKE: 128,
} as const;

/** Start at login (G25), as the desktop's autostart entry says. `tray`: start hidden in the
 *  tray (without an entry: what turning it on chooses). */
export interface Autostart {
  enabled: boolean;
  tray: boolean;
}

/** A profile in a settings file to import (G22), and whether one with its id exists here. */
export interface ImportProfile {
  id: string;
  name: string;
  exists: boolean;
  /** Where it connects, in a few words. */
  target: string;
  /** SSH options that run commands or open this computer to the server: imported only if accepted. */
  risky_options: string[];
}

/** "Set up your IRC" (G18): the networks offered and the nick to suggest. */
export interface IrcSetupInfo {
  presets: { key: string; label: string; host: string; port: number }[];
  nick: string;
}

/** How a network signs in; `keep`: as it does now (editing a network). */
export type IrcSignIn = { kind: 'none' } | { kind: 'nick_serv'; password: string } | { kind: 'sasl'; username: string; password: string } | { kind: 'keep' };

/** The form sent to `setup_irc` (src-tauri/src/irc_setup.rs). */
export interface IrcSetupForm {
  name: string;
  host: string;
  port: number;
  tls: boolean;
  nick: string;
  sign_in: IrcSignIn;
  channels: string[];
  autoconnect: boolean;
  logs: boolean;
}

/** The built-in WeeChat's service (desktop.rs `ManagedStatus`). */
export interface ManagedStatus {
  /** The version installed (`weechat-headless --version`), which a restart runs. */
  weechat_version: string | null;
  provisioned: boolean;
  active: boolean;
  /** Started at login. */
  enabled: boolean;
  /** When it last started (seconds since the epoch), while it runs. */
  since: number | null;
  dir: string;
  socket: string;
  unit: string;
  unit_installed: boolean;
}

/** A file held for the upload sheet. */
export interface Prepared {
  id: string;
  name: string;
  size: number;
  mime: string;
  /** `blether-media:` URL of an image, for the thumbnail. */
  preview: string | null;
}

export interface UploadRecord {
  ident: string;
  delkey: string;
  server: string;
  name: string;
  link: string;
  /** ms since epoch */
  time: number;
  /** The link that deletes it from the server (src/upload.rs `Share`). */
  delete_link: string | null;
  /** When the server deletes it by itself, ms since epoch. */
  expires: number;
}

/** A fetched media preview (src/media.rs `Preview`). */
export interface MediaPreview {
  kind: 'image' | 'audio' | 'video' | 'text';
  src: string | null;
  mime: string;
  bytes: number | null;
  width: number | null;
  height: number | null;
  name: string | null;
  files: { name: string; text: string; truncated: boolean }[];
}
