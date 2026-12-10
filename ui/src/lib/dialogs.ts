// File choosers for Settings (G22). The e2e suites cannot drive the native dialog (it is
// outside the web view), so they may queue the paths it would return in
// `window.__bletherDialogAnswers`; nothing else sets it.

import { open, save } from '@tauri-apps/plugin-dialog';

type Filter = { name: string; extensions: string[] };

function queued(): string | undefined {
  const q = (window as unknown as { __bletherDialogAnswers?: string[] }).__bletherDialogAnswers;
  return Array.isArray(q) ? q.shift() : undefined;
}

/** A file to write, or null if the dialog was cancelled. */
export async function chooseSavePath(title: string, defaultPath: string, filters: Filter[]): Promise<string | null> {
  const answer = queued();
  if (answer !== undefined) return answer;
  return await save({ title, defaultPath, filters });
}

/** A file to read, or null if the dialog was cancelled. */
export async function chooseOpenPath(title: string, filters: Filter[]): Promise<string | null> {
  const answer = queued();
  if (answer !== undefined) return answer;
  const path = await open({ title, multiple: false, directory: false, filters });
  return typeof path === 'string' ? path : null;
}
