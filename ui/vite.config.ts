import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Fonts are given as woff2 alone: every WebView Blether runs in (WebKitGTK 4.1, Android 8+)
// reads it, so the woff and ttf copies that KaTeX and Fontsource list after it are never
// fetched, and are left out of the build.
const woff2Only = {
  postcssPlugin: 'blether-woff2-only',
  Declaration: {
    src(decl: { value: string; parent?: { type: string; name?: string } }) {
      if (decl.parent?.type !== 'atrule' || decl.parent.name !== 'font-face' || !decl.value.includes('woff2')) return;
      decl.value = decl.value.replace(/,\s*url\(\s*['"]?[^'")]+\.(?:woff|ttf)['"]?\s*\)\s*format\(\s*['"](?:woff|truetype)['"]\s*\)/g, '');
    },
  },
};

// Set by `cargo tauri android dev`: the address the phone or emulator reaches this machine at.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // TAURI_ENV_PLATFORM ('linux', 'android') picks what the build includes (lib/platform.ts).
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  server: {
    port: 5173,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: 'ws', host, port: 5174 } : undefined,
    watch: { ignored: ['**/src-tauri/**', '**/target/**'] },
  },
  css: { postcss: { plugins: [woff2Only] } },
  build: { target: 'es2022', sourcemap: false },
  test: { environment: 'node', include: ['src/**/*.test.ts'] },
});
