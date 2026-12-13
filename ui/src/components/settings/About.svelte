<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { app } from '../../lib/app.svelte';
  import type { Prefs } from '../../lib/types';
  import { ANDROID } from '../../lib/platform';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();

  /** Self-update (src-tauri/src/updates.rs): how Blether was installed, and what it follows. */
  type UpdateStatus = {
    supported: boolean;
    kind: 'appimage' | 'script' | 'package' | 'dev';
    location: string | null;
    version: string;
    channel: 'releases' | 'main';
    installed: string | null;
  };
  let update = $state<UpdateStatus | null>(null);
  let checking = $state(false);
  let checkResult = $state<{ text: string; error?: boolean } | null>(null);
  if (!ANDROID)
    invoke<UpdateStatus>('update_status')
      .then((s) => (update = s))
      .catch(() => {});
  // Android: no self-update; the channel's newest APK is offered for download (mobile.rs).
  type AndroidUpdate = { version: string; channel: 'releases' | 'main'; newer: string | null; url: string | null };
  let androidUpdate = $state<AndroidUpdate | null>(null);
  if (ANDROID)
    invoke<AndroidUpdate>('android_update', { check: false })
      .then((u) => (androidUpdate = u))
      .catch(() => {});
  async function checkAndroid() {
    checking = true;
    checkResult = null;
    try {
      androidUpdate = await invoke<AndroidUpdate>('android_update', { check: true });
      if (!androidUpdate.newer) checkResult = { text: 'Up to date.' };
    } catch (e) {
      checkResult = { text: String(e), error: true };
    } finally {
      checking = false;
    }
  }
  const channel = $derived(
    prefs.update_channel === 'main' || prefs.update_channel === 'releases' ? prefs.update_channel : (update?.channel ?? androidUpdate?.channel ?? 'releases'),
  );
  const installedHow = $derived(
    !update
      ? ''
      : update.kind === 'appimage'
        ? `AppImage: ${update.location}`
        : update.kind === 'script'
          ? `Installed in ${update.location} by the install script`
          : update.kind === 'package'
            ? 'Installed with your package manager'
            : 'A development build',
  );
  async function checkNow() {
    checking = true;
    checkResult = null;
    try {
      const v = await invoke<string | null>('update_check');
      checkResult = { text: v ? `Blether ${v} is installed: restart to use it.` : 'Up to date.' };
    } catch (e) {
      checkResult = { text: String(e), error: true };
    } finally {
      checking = false;
    }
  }
  const README = 'https://github.com/sekhnat/blether#readme';
</script>

<Toggles bind:prefs list={TOGGLES.About} />
{#if ANDROID}
  <div class="row" data-about-version>
    <span>Blether {androidUpdate?.version ?? ''}<small>The Android app, from GitHub.</small></span>
    <button class="btn" data-about-readme onclick={() => openUrl(README).catch(() => {})}>Read me</button>
  </div>
  <div class="row" data-setting="update_channel">
    <span>Updates from<small>Releases: tested versions. Main: a build of every change as it lands; newer, less tested.</small></span>
    <div class="seg">
      <button class:on={channel === 'releases'} data-value="releases" onclick={() => (prefs.update_channel = 'releases')}>Releases</button>
      <button class:on={channel === 'main'} data-value="main" onclick={() => (prefs.update_channel = 'main')}>Main</button>
    </div>
  </div>
  <label class="row" data-setting="check_updates">
    <span
      >Check for updates automatically<small
        >Once a day, when Blether opens, it looks for a newer version on GitHub and offers it to download. Android installs it.</small
      ></span
    >
    <input type="checkbox" bind:checked={prefs.check_updates} />
  </label>
  <div class="row">
    <span
      >{#if androidUpdate?.newer}<small data-update-result>Blether {androidUpdate.newer} is out: download and open it to install.</small
        >{:else if checkResult}<small class:error={checkResult.error} data-update-result>{checkResult.text}</small>{/if}</span
    >
    {#if androidUpdate?.url}
      <button class="btn primary" data-update-download onclick={() => openUrl(androidUpdate!.url!).catch(() => {})}>Download</button>
    {:else}
      <button class="btn" data-update-check disabled={checking} onclick={checkAndroid}>{checking ? 'Checking…' : 'Check now'}</button>
    {/if}
  </div>
{/if}
{#if !ANDROID}
  <div class="row" data-about-version>
    <span>Blether {update?.version ?? ''}<small>{installedHow}</small></span>
    <button class="btn" data-about-readme onclick={() => openUrl(README).catch(() => {})}>Read me</button>
  </div>
  {#if update?.supported}
    <label class="row" data-setting="update_automatically">
      <span
        >Update automatically<small
          >New versions are downloaded from GitHub, checked against Blether's signing key and installed. They take effect when
          Blether restarts.</small
        ></span
      >
      <input type="checkbox" bind:checked={prefs.update_automatically} />
    </label>
    <div class="row" data-setting="update_channel">
      <span>Updates from<small>Releases: tested versions. Main: a build of every change as it lands; newer, less tested.</small></span>
      <div class="seg">
        <button class:on={channel === 'releases'} data-value="releases" onclick={() => (prefs.update_channel = 'releases')}>Releases</button>
        <button class:on={channel === 'main'} data-value="main" onclick={() => (prefs.update_channel = 'main')}>Main</button>
      </div>
    </div>
    <div class="row">
      <span
        >{#if checkResult}<small class:error={checkResult.error} data-update-result>{checkResult.text}</small>{:else if update.installed}<small
            data-update-result>Blether {update.installed} is installed: restart to use it.</small
          >{/if}</span
      >
      <button class="btn" data-update-check disabled={checking} onclick={checkNow}>{checking ? 'Checking…' : 'Check now'}</button>
    </div>
  {:else if update}
    <p class="note" data-update-unsupported>
      {update.kind === 'package' ? 'Installed with your package manager: update Blether there.' : 'A development build: it does not update itself.'}
    </p>
  {/if}
{/if}
