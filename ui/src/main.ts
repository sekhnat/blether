import { invoke } from '@tauri-apps/api/core';
import { mount } from 'svelte';
import './app.css';
import './themes/cyber.css';
import App from './App.svelte';
import { viewport } from './lib/platform';

// Marked for the styles that differ on Android (app.css: no text selection by long press).
if (import.meta.env.TAURI_ENV_PLATFORM === 'android') document.documentElement.dataset.platform = 'android';
// No pinch zoom on Android (lib/platform.ts `viewport`).
document.querySelector('meta[name=viewport]')?.setAttribute('content', viewport());

// Errors nothing caught go to Blether's log (logcat on Android, where the page of a release
// cannot be inspected), with where they came from.
{
  const report = (what: unknown) => {
    const e = what instanceof Error ? what : null;
    const message = e ? `${e.name}: ${e.message}\n${e.stack ?? ''}` : String(what);
    invoke('page_error', { message }).catch(() => {});
  };
  addEventListener('error', (e) => report(e.error ?? e.message));
  addEventListener('unhandledrejection', (e) => report(e.reason));
}

export default mount(App, { target: document.getElementById('app')! });
