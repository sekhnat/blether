import { mount } from 'svelte';
import './app.css';
import './themes/cyber.css';
import App from './App.svelte';

// The other looks are left out of the Android build, which has only Cyber (the condition is
// a constant there, so the import and its fonts are dropped). Loaded before the app mounts,
// so the desktop never shows a frame without its theme.
if (import.meta.env.TAURI_ENV_PLATFORM !== 'android') {
  await import('./themes/desktop');
}

// Marked for the styles that differ on Android (app.css: no text selection by long press).
if (import.meta.env.TAURI_ENV_PLATFORM === 'android') document.documentElement.dataset.platform = 'android';

export default mount(App, { target: document.getElementById('app')! });
