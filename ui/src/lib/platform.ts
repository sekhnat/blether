/** Which platform this build is for, fixed when it is built (Tauri sets TAURI_ENV_PLATFORM
 *  for `vite build`), so code for the other platform can be left out of the bundle. Tests
 *  and plain `vite` builds count as the desktop. */
export const PLATFORM: string = import.meta.env.TAURI_ENV_PLATFORM ?? 'linux';

/** The Android app: Cyber only, touch first, no tray, window frame or local WeeChat. */
export const ANDROID: boolean = PLATFORM === 'android';

/** Preferences that do nothing on Android, so their switches are not shown there: no tray or
 *  window title, sounds belong to Android's notification channels, and custom CSS needs a
 *  file the user can edit. */
export const DESKTOP_ONLY_PREFS: ReadonlySet<string> = new Set(['close_to_tray', 'tray_badge', 'title_unread_count', 'sound_when_focused', 'custom_css']);

/** Preferences only Android has. */
export const ANDROID_ONLY_PREFS: ReadonlySet<string> = new Set(['background_connection', 'connect_on_boot', 'highlights_in_service', 'swipe_drawer', 'push_notifications']);

/** Settings sections Android leaves out (keyboard shortcuts need a keyboard). */
export const DESKTOP_ONLY_SECTIONS: ReadonlySet<string> = new Set(['Keyboard']);

/** Text worded for the platform: on Android menus open with a long press, Blether's files
 *  are in its private storage rather than a folder the user can open, it runs on a phone or
 *  tablet rather than a computer, and there is no keyboard to name shortcuts for. */
export function platformText(text: string, android = ANDROID): string {
  if (!android) return text;
  return text
    .replace(/ \(~\/\.local\/share\/blether\)/g, '')
    .replace(/\bright-click\b/g, 'long-press')
    .replace(/\bRight-click\b/g, 'Long-press')
    .replace(/\bthis computer\b/g, 'this device')
    .replace(/ \((?:(?:Ctrl|Alt|Shift)\+[^)]*|Enter|Esc)\)/g, '');
}
