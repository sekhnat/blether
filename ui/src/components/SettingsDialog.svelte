<script lang="ts">
  import { modal } from '../lib/dialog';
  import { untrack } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { adopt, changedKeys, copy, withEdits } from '../lib/draft';
  import { look } from '../lib/looks';
  import type { Prefs } from '../lib/types';
  import { ANDROID, DESKTOP_ONLY_SECTIONS } from '../lib/platform';
  import Icon from './Icon.svelte';
  import About from './settings/About.svelte';
  import Appearance from './settings/Appearance.svelte';
  import Connection from './settings/Connection.svelte';
  import Keyboard from './settings/Keyboard.svelte';
  import Media from './settings/Media.svelte';
  import Messages from './settings/Messages.svelte';
  import Networks from './settings/Networks.svelte';
  import Scripts from './settings/Scripts.svelte';
  import Filters from './settings/Filters.svelte';
  import Ignores from './settings/Ignores.svelte';
  import Aliases from './settings/Aliases.svelte';
  import Triggers from './settings/Triggers.svelte';
  import Plugins from './settings/Plugins.svelte';
  import SecuredData from './settings/SecuredData.svelte';
  import Relay from './settings/Relay.svelte';
  import Proxies from './settings/Proxies.svelte';
  import Logs from './settings/Logs.svelte';
  import WeechatOptions from './settings/WeechatOptions.svelte';
  import Notifications from './settings/Notifications.svelte';
  import Theme from './settings/Theme.svelte';
  import Toggles from './settings/Toggles.svelte';
  import Uploads from './settings/Uploads.svelte';
  import { FIRST_WEECHAT_SECTION, SECTIONS, TOGGLES, type Section } from './settings/toggles';
  import './settings/settings.css';

  // The dialog's own copy (nested objects too: theme accents and tuning, media providers),
  // kept in step with the settings field by field: see lib/draft.ts.
  let base = copy(app.prefs);
  let prefs = $state<Prefs>(copy(app.prefs));
  const sections = SECTIONS.filter((s) => !ANDROID || !DESKTOP_ONLY_SECTIONS.has(s));
  // The Theme section is named after the current theme ("River settings" in Appearance opens it).
  const current = $derived(look(prefs.theme));
  const sectionName = (s: Section) => (s === 'Theme' ? current.name : s === 'WeeChat' ? 'WeeChat options' : s === 'Secured' ? 'Secured data' : s);

  let section = $state<Section>((SECTIONS as readonly string[]).includes(app.settingsSection ?? '') ? (app.settingsSection as Section) : 'Appearance');
  app.settingsSection = null;
  $effect(() => {
    if (!sections.includes(section)) section = 'Appearance';
  });

  // An edit here is saved over the settings as they are now (a change made elsewhere is kept).
  $effect(() => {
    const mine = $state.snapshot(prefs) as Prefs;
    untrack(() => {
      if (!changedKeys(base, mine).length) return;
      const next = withEdits(app.prefs, mine, base);
      base = copy(next);
      app.savePrefs(next);
    });
  });
  // A change made elsewhere shows here, unless the field has an edit of its own.
  $effect(() => {
    const now = app.prefs;
    untrack(() => {
      const mine = $state.snapshot(prefs) as Prefs;
      const next = adopt(mine, base, now);
      base = copy(now);
      for (const k of changedKeys(mine, next)) (prefs as Record<keyof Prefs, unknown>)[k] = next[k];
    });
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop settings-scope" onclick={(e) => e.target === e.currentTarget && (app.settingsOpen = false)}>
  <div class="dialog settings" role="dialog" use:modal aria-label="Settings">
    <header>
      <h2>Settings</h2>
      <button class="icon-btn" onclick={() => (app.settingsOpen = false)} aria-label="Close"><Icon name="x" /></button>
    </header>
    <div class="columns">
      <nav aria-label="Settings sections">
        {#each sections as s (s)}
          {#if s === FIRST_WEECHAT_SECTION}<div class="nav-group" aria-hidden="true">WeeChat</div>{/if}
          <button class:on={section === s} aria-current={section === s ? 'page' : undefined} data-section-link={s} onclick={() => (section = s)}>{sectionName(s)}</button>
        {/each}
      </nav>
      <div class="body" data-section={section}>
        <h3>{sectionName(section)}</h3>
        {#if section === 'Appearance'}
          <Appearance bind:prefs bind:section />
        {:else if section === 'Theme'}
          <Theme bind:prefs />
        {:else if section === 'Sidebar'}
          <Toggles bind:prefs list={TOGGLES.Sidebar} />
        {:else if section === 'Messages'}
          <Messages bind:prefs />
        {:else if section === 'Media'}
          <Media bind:prefs />
        {:else if section === 'Notifications'}
          <Notifications bind:prefs />
        {:else if section === 'Uploads'}
          <Uploads bind:prefs />
        {:else if section === 'Connection'}
          <Connection bind:prefs />
        {:else if section === 'Networks'}
          <Networks />
        {:else if section === 'WeeChat'}
          <WeechatOptions />
        {:else if section === 'Scripts'}
          <Scripts />
        {:else if section === 'Filters'}
          <Filters />
        {:else if section === 'Ignores'}
          <Ignores />
        {:else if section === 'Aliases'}
          <Aliases />
        {:else if section === 'Triggers'}
          <Triggers />
        {:else if section === 'Plugins'}
          <Plugins />
        {:else if section === 'Secured'}
          <SecuredData />
        {:else if section === 'Relay'}
          <Relay />
        {:else if section === 'Proxies'}
          <Proxies />
        {:else if section === 'Logs'}
          <Logs />
        {:else if section === 'Keyboard'}
          <Keyboard bind:prefs />
        {:else if section === 'About'}
          <About bind:prefs />
        {/if}
      </div>
    </div>
  </div>
</div>

