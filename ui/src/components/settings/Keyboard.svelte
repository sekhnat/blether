<script lang="ts">
  import type { Prefs } from '../../lib/types';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();
</script>

<Toggles bind:prefs list={TOGGLES.Keyboard} />
<dl class="keys">
  <dt><kbd>Ctrl</kbd> <kbd>K</kbd></dt><dd>Jump to a buffer or person, or find a /command</dd>
  <dt><kbd>Alt</kbd> <kbd>A</kbd></dt><dd>Next buffer with activity</dd>
  <dt><kbd>Alt</kbd> <kbd>↑</kbd> <kbd>↓</kbd></dt><dd>Previous / next buffer</dd>
  <dt><kbd>Alt</kbd> <kbd>1</kbd>…<kbd>9</kbd></dt><dd>Buffer by position</dd>
  <dt><kbd>Tab</kbd></dt><dd>Complete nick or command (WeeChat completion)</dd>
  <dt><kbd>Shift</kbd> <kbd>Enter</kbd></dt><dd>New line</dd>
  <dt><kbd>Ctrl</kbd> <kbd>B</kbd> / <kbd>I</kbd> / <kbd>U</kbd></dt><dd>Bold, italic, underline (IRC buffers; colours from the message box's formatting button)</dd>
  <dt><kbd>Ctrl</kbd> <kbd>,</kbd></dt><dd>Settings</dd>
</dl>
