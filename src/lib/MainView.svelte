<script lang="ts">
  /** The main view: the list and the settings beside it, the bar of the run below. */
  import QueueView from "./QueueView.svelte";
  import SettingsPanel from "./SettingsPanel.svelte";
  import RunBar from "./RunBar.svelte";
  import { store } from "./store.svelte";
</script>

<div class="main">
  <div class="cols">
    <QueueView />
    {#if !store.settings?.left_panel_collapsed}<SettingsPanel />{/if}
  </div>
  <RunBar />
</div>

<style>
  .main {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 4px 18px 18px;
  }
  .cols {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 18px;
  }
</style>
