/// <reference types="svelte" />
/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Set by the Tauri CLI when it runs the build: 'linux', 'android', … */
  readonly TAURI_ENV_PLATFORM?: string;
}
