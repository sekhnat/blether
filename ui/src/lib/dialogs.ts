// File choosers. The dialogs are opened by Blether's core, which remembers what was chosen:
// it reads or writes a file for the page only if the person chose it there (or dropped it on
// the window). The e2e suites cannot drive the native dialog (it is outside the web view), so
// they may queue the paths it would return in `window.__bletherDialogAnswers`; only a build
// with the test-hooks feature accepts those.

import { invoke } from '@tauri-apps/api/core';

type Filter = { name: string; extensions: string[] };

function queued(): string | undefined {
  const q = (window as unknown as { __bletherDialogAnswers?: string[] }).__bletherDialogAnswers;
  return Array.isArray(q) ? q.shift() : undefined;
}

/** A file to write, or null if the dialog was cancelled. */
export async function chooseSavePath(title: string, defaultPath: string, filters: Filter[]): Promise<string | null> {
  const answer = queued();
  if (answer !== undefined) return invoke<string>('choose_answered', { path: answer });
  return invoke<string | null>('choose_save', { title, defaultPath, filters });
}

/** A file to read, or null if the dialog was cancelled. */
export async function chooseOpenPath(title: string, filters: Filter[] = []): Promise<string | null> {
  const answer = queued();
  if (answer !== undefined) return invoke<string>('choose_answered', { path: answer });
  return invoke<string | null>('choose_open', { title, filters });
}
