<script lang="ts">
  /**
   * The frameless window's own title bar: drag area (double-click maximizes), what was saved so far, the
   * pending-update indicator, theme button, Settings / Back, minimize, maximize, hide
   * to tray. The indicator ("Güncelle · vX", or "Güncelleme Bekliyor · vX" while a run holds a downloaded
   * update back) opens Settings > Updates; nothing is installed by the click itself.
   */
  import Icon from "./Icon.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import { store } from "./store.svelte";
  import { toggledTheme } from "./prefs";
  import { update } from "./update.svelte";
  import { indicator } from "./updates";
  import { size } from "./format";

  let { title = "", onBack = null }: { title?: string; onBack?: (() => void) | null } = $props();

  /** A press on the empty part of the bar moves the window (the app starts the OS move loop). */
  function drag(e: MouseEvent) {
    if (e.button !== 0 || e.detail > 1 || (e.target as HTMLElement).closest("button, input")) return;
    void store.win("window_start_drag");
  }
  function maximize(e: MouseEvent) {
    if ((e.target as HTMLElement).closest("button, input")) return;
    void store.win("window_toggle_maximize");
  }
  function flipTheme() {
    void store.set({ theme: toggledTheme(store.theme) });
  }
  /** Hidden on Settings > Updates itself (the card says it all there). */
  const pill = $derived(!(store.view === "settings" && store.section === "update") ? indicator(update.status) : null);
  const saved = $derived(store.app?.saved.bytes ?? 0);
  function openUpdate() {
    store.view = "settings";
    store.section = "update";
  }
</script>

<header class="bar" onmousedown={drag} ondblclick={maximize} role="presentation">
  {#if onBack}
    <button class="icon-btn" {@attach tip(() => tr("back"))} aria-label={tr("back")} data-back onclick={onBack}>
      <Icon name="back" />
    </button>
    <h1 class="title">{title}</h1>
  {:else}
    <div class="brand">
      <span class="logo" aria-hidden="true"><Icon name="logo" size={19} /></span>
      <h1>{tr("appName")}</h1>
    </div>
    {#if saved > 0}
      <span class="saved" {@attach tip(() => trf("savedSoFar", { size: size(saved, store.lang), n: store.app?.saved.files ?? 0 }))}><Icon name="sparkle" size={13} />{size(saved, store.lang)}</span>
    {/if}
  {/if}
  <div class="spacer"></div>
  {#if pill}
    {const waiting = $derived(pill.key === "updatePendingPill")}
    <button class={["pill", { waiting }]} {@attach tip(() => waiting ? tr("updatePendingTip") : tr("updateTip"))} onclick={openUpdate}>
      <Icon name={waiting ? "clock" : "download"} size={14} />
      <span>{trf(pill.key, { v: pill.version })}</span>
    </button>
  {/if}
  <button class="icon-btn" {@attach tip(() => tr("themeToggle"))} aria-label={tr("themeToggle")} onclick={flipTheme}>
    <Icon name={store.theme === "dark" ? "sun" : "moon"} />
  </button>
  {#if !onBack}
    <button class="icon-btn" {@attach tip(() => tr("settings"))} aria-label={tr("settings")} onclick={() => (store.view = "settings")}>
      <Icon name="gear" />
    </button>
  {/if}
  <div class="win">
    <button class="win-btn" {@attach tip(() => tr("minimize"))} aria-label={tr("minimize")} onclick={() => store.win("window_minimize")}>
      <Icon name="minus" size={15} />
    </button>
    <button class="win-btn" {@attach tip(() => tr("maximize"))} aria-label={tr("maximize")} onclick={() => store.win("window_toggle_maximize")}>
      <Icon name="square" size={13} />
    </button>
    <button class="win-btn close" {@attach tip(() => tr("hideToTray"))} aria-label={tr("hideToTray")} onclick={() => store.win("window_hide")}>
      <Icon name="x" size={15} />
    </button>
  </div>
</header>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 12px 8px 18px;
    flex: none;
    min-width: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }
  .logo {
    width: 30px;
    height: 30px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    color: var(--accent-text);
    box-shadow: var(--raised-sm);
    flex: none;
  }
  /* what was saved since the app is used */
  .saved {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 11px 0 9px;
    margin-left: 6px;
    border-radius: 13px;
    box-shadow: var(--inset-sm);
    font-size: 11.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--ok-text);
  }
  h1 {
    font-size: 15px;
    font-weight: 650;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .title {
    min-width: 0;
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
  /* the pending-update indicator: a small raised pill, the icon in the accent (amber while it waits for a session) */
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 0 1 auto;
    height: 30px;
    padding: 0 12px 0 10px;
    border-radius: 15px;
    box-shadow: var(--raised-sm);
    font-size: 12px;
    font-weight: 600;
    color: var(--text);
    transition: box-shadow 0.15s;
  }
  .pill span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pill :global(svg) {
    flex: none;
    color: var(--accent);
  }
  .pill.waiting :global(svg) {
    color: var(--warn);
  }
  .pill:active {
    box-shadow: var(--inset-sm);
  }
  .win {
    display: flex;
    gap: 4px;
    margin-left: 4px;
  }
  .win-btn {
    width: 30px;
    height: 30px;
    border-radius: 9px;
    display: grid;
    place-items: center;
    color: var(--muted);
    background: transparent;
    transition:
      background-color 0.15s,
      color 0.15s;
  }
  .win-btn:hover {
    color: var(--text);
    background: color-mix(in srgb, var(--text) 8%, transparent);
  }
  .win-btn.close:hover {
    color: #fff;
    background: #e5534b;
  }
</style>
