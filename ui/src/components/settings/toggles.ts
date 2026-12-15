// The sections of Settings, and the switches each shows (components/settings/Toggles.svelte).
import type { Prefs } from '../../lib/types';
import { ANDROID, ANDROID_ONLY_PREFS, DESKTOP_ONLY_PREFS, platformText } from '../../lib/platform';

type BoolKey = { [K in keyof Prefs]-?: Prefs[K] extends boolean ? K : never }[keyof Prefs];
/** `needs`: a switch that does nothing unless another one is on (shown off and disabled). */
export type Toggle = { key: BoolKey; label: string; help?: string; needs?: BoolKey };

export const SECTIONS = [
  'Appearance',
  'Theme',
  'Sidebar',
  'Messages',
  'Media',
  'Notifications',
  'Uploads',
  'Connection',
  'Keyboard',
  'About',
  // Managing the connected WeeChat: grouped under its name in the list.
  'Networks',
  'WeeChat',
  'Scripts',
  'Filters',
  'Ignores',
  'Aliases',
  'Triggers',
  'Plugins',
  'Secured',
  'Relay',
  'Proxies',
  'Logs',
] as const;
export type Section = (typeof SECTIONS)[number];
/** The first section of the WeeChat group. */
export const FIRST_WEECHAT_SECTION: Section = 'Networks';

const ALL_TOGGLES: Partial<Record<Section, Toggle[]>> = {
  Appearance: [
    { key: 'monospace', label: 'Monospace messages' },
    { key: 'time_format_24h', label: '24-hour clock' },
  ],
  Sidebar: [
    { key: 'swipe_drawer', label: 'Swipe right to open the buffer list', help: 'Anywhere on the messages; a swipe left closes it. A swipe from the very edge stays Android\'s Back gesture.' },
    { key: 'sidebar_unread_only', label: 'Only show buffers with unread messages', help: 'The current buffer and pinned buffers stay visible.' },
    { key: 'sidebar_unread_button', label: 'Show the unread filter button', help: 'A button at the top of the sidebar that turns the option above on and off.' },
    { key: 'sidebar_unread_includes_low', label: 'Count joins and parts as unread' },
    { key: 'pinned_section', label: 'Show pinned buffers in their own section', help: 'Pin a buffer from its right-click menu or the pin button above the messages.' },
    {
      key: 'sidebar_highlights_on_top',
      label: 'Move buffers that mention you to the top',
      help: 'Buffers with a highlight or a private message are listed in a Highlights section under Mentions. Once read and you open another buffer, they go back under their server.',
    },
    {
      key: 'respect_weechat_pinned',
      label: "Respect WeeChat's pinned buffer variable",
      help: 'Buffers with the local variable "pinned" set to true (as Glowing Bear pins them) count as pinned.',
    },
    { key: 'sidebar_group_by_server', label: 'Group buffers by server', help: 'When off, buffers are listed in WeeChat buffer-number order.' },
    { key: 'sidebar_filter_field', label: 'Filter field in sidebar', help: 'Replaces the "Jump to…" button. Enter opens the top match, Esc clears it.' },
    { key: 'mark_all_read_menu', label: 'Show "Mark all as read"', help: 'In the ⋯ menu at the top of the sidebar.' },
    { key: 'mark_all_read_confirm', label: 'Ask before marking all as read' },
    {
      key: 'show_hidden_buffers',
      label: 'Show hidden buffers',
      help: 'Buffers hidden in WeeChat (/buffer hide) are listed in a Hidden section at the bottom. Hide and Unhide are in the buffer menu.',
    },
  ],
  Messages: [
    { key: 'show_join_part', label: 'Show joins, parts and quits' },
    {
      key: 'hide_filtered_lines',
      label: 'Hide lines filtered by WeeChat',
      help: 'Lines your WeeChat filters (/filter) hide. When off, they show dimmed. Filters changed with /filter here apply at once; for ones changed elsewhere, use "Reapply WeeChat filters" in the quick switcher.',
    },
    {
      key: 'nick_click_query',
      label: 'Clicking a member opens a private chat',
      help: 'When off, a click mentions them in the composer and a double-click opens the chat. Mention is also in the right-click menu.',
    },
    {
      key: 'show_buffer_keys',
      label: 'Show the keys of WeeChat tool buffers',
      help: 'Buffers such as /fset and /script have their own keys; they show as buttons under the header, and a click does what the key does in WeeChat.',
    },
    {
      key: 'keep_drafts',
      label: 'Keep unsent text and sent lines after a restart',
      help: 'Saved per buffer in drafts.json in Blether\'s data folder (~/.local/share/blether), readable only by you. Turning this off stops saving; the file stays until deleted below.',
    },
    {
      key: 'show_weechat_input',
      label: "Show WeeChat's input line",
      help: "When you also use WeeChat in a terminal: what is typed there shows under the message box, and a click copies it here. Blether never changes WeeChat's input.",
    },
    { key: 'show_nicklist', label: 'Show member list' },
    { key: 'link_channels', label: 'Link channel names', help: 'In IRC buffers, #channel opens the channel, joining it if needed.' },
    { key: 'colour_swatches', label: 'Show colour swatches', help: 'A small square after colour values such as #ff8800 or rgb(0, 128, 255).' },
    {
      key: 'math',
      label: 'Render maths',
      help: 'Formulas between $$ … $$ (display) or \\( … \\) (inline), rendered with KaTeX. Loaded only when on.',
    },
  ],
  Notifications: [
    { key: 'notifications', label: 'Notify on highlights and private messages' },
    { key: 'sound_when_focused', label: 'Play the sound even when Blether is focused', help: 'Never for the buffer you are reading.' },
    { key: 'tray_badge', label: 'Unread badge on tray icon' },
    { key: 'title_unread_count', label: 'Unread count in window title' },
    {
      key: 'mentions_history',
      label: 'Keep a history of mentions on this computer',
      help: "Lines that mention you are kept in mentions.jsonl in Blether's data folder (~/.local/share/blether), readable only by you, for the Mentions view. Turning this off stops keeping them; the file stays until deleted below.",
    },
    {
      key: 'watch_join',
      label: 'Tell me when a watched nick joins a channel',
      help: 'Nicks are watched from their menu (right-click a nick). Joins to several channels at once make one notification.',
    },
    { key: 'watch_message', label: '… when a watched nick says something, in any channel' },
    { key: 'watch_quit', label: '… when a watched nick leaves IRC' },
  ],
  Media: [
    { key: 'media_nsfw_guard', label: 'Never show automatically in messages mentioning NSFW' },
    {
      key: 'media_iframes_auto',
      label: 'Load embedded players automatically',
      help: 'Players (YouTube, Spotify, …) run the site’s own scripts, so by default they wait for a click even in automatic mode.',
    },
  ],
  Uploads: [
    { key: 'upload_confirm', label: 'Ask before uploading' },
    { key: 'upload_strip_metadata', label: 'Remove location and camera data', help: 'From JPEG, PNG and WebP images, without re-encoding them. Other photos (HEIC, TIFF…) are not uploaded while this is on.' },
    { key: 'upload_hide_name', label: 'Hide the file name', help: 'The upload is named "upload.png" and so on. Only people with the link could see the name anyway.' },
    { key: 'upload_auto_send', label: 'Send immediately after upload', help: 'Otherwise the link is put in the message box.' },
    { key: 'upload_history', label: 'Remember my uploads so I can delete them', help: 'Kept on this computer until they expire (12 hours).' },
  ],
  Connection: [
    {
      key: 'close_to_tray',
      label: 'Keep running in the system tray when the window is closed',
      help: 'You stay connected and get notifications. Click the tray icon to bring the window back; right-click it to quit.',
    },
    {
      key: 'background_connection',
      label: 'Stay connected in the background',
      help: 'Blether keeps the connection to WeeChat open while it is not on screen, so highlights and private messages notify you; Android shows a notification meanwhile. Off: Android pauses Blether soon after you leave it, so nothing notifies until you come back; it disconnects after five minutes, and catches up when you return.',
    },
    {
      key: 'connect_on_boot',
      label: 'Connect when the phone starts',
      help: 'To the last connection, in the background, as "Stay connected in the background" keeps it (which this needs). Connections that do not remember their password are not connected.',
      needs: 'background_connection',
    },
    {
      key: 'highlights_in_service',
      label: 'Show highlights in the connection notification',
      help: 'The dark "Stay connected" notification also lists the latest highlights and private messages (expand it; tap one to open its buffer), until you open Blether. Their own notifications still show as before. Android lets only this notification have a dark background.',
      needs: 'background_connection',
    },
    { key: 'connect_on_launch', label: 'Connect on launch', help: 'Connections that do not remember their password ask for it instead.' },
    { key: 'restore_last_buffer', label: 'Reopen last buffer' },
    {
      key: 'sync_read_state',
      label: 'Sync read state with WeeChat',
      help: "Reading a buffer here also clears it in WeeChat's hotlist and moves its read marker, as seen in the terminal and other clients. When off, Blether keeps its own unread counts.",
    },
  ],
};

// On Android: without the switches that do nothing there, and with help worded for touch.
export const TOGGLES: Partial<Record<Section, Toggle[]>> = Object.fromEntries(
  Object.entries(ALL_TOGGLES).map(([sec, list]) => [
    sec,
    list.filter((t) => (ANDROID ? !DESKTOP_ONLY_PREFS.has(t.key) : !ANDROID_ONLY_PREFS.has(t.key))).map((t) => ({ ...t, label: platformText(t.label), help: t.help && platformText(t.help) })),
  ]),
);
