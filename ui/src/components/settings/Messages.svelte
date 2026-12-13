<script lang="ts">
  import { app } from '../../lib/app.svelte';
  import type { Prefs } from '../../lib/types';
  import Toggles from './Toggles.svelte';
  import { TOGGLES } from './toggles';

  let { prefs = $bindable() }: { prefs: Prefs } = $props();
  let draftsDeleted = $state(false);
  async function deleteDrafts() {
    await app.deleteSavedDrafts();
    draftsDeleted = true;
  }
</script>

<Toggles bind:prefs list={TOGGLES.Messages} />
<div class="row" data-setting="paste_confirm_lines">
  <span
    >Ask before sending more than<small
      >Pasted or typed text with more lines is sent as one message per line on IRC; above this many, Blether asks first. 0 = never ask.</small
    ></span
  >
  <input
    class="text num"
    type="number"
    min="0"
    max="1000"
    aria-label="Lines before asking"
    value={prefs.paste_confirm_lines}
    onchange={(e) => {
      const n = Math.round(Number(e.currentTarget.value));
      prefs.paste_confirm_lines = Number.isFinite(n) ? Math.max(0, Math.min(1000, n)) : 5;
    }}
  />
  <span class="val">lines</span>
</div>
<div class="row" data-delete-drafts>
  <span>Saved drafts<small>{draftsDeleted ? 'Deleted.' : 'Remove drafts.json now. What is typed in this session stays.'}</small></span>
  <button class="btn" onclick={deleteDrafts}>Delete saved drafts</button>
</div>
