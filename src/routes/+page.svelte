<script lang="ts">
  import { onMount } from "svelte";
  import "../app.css";
  import "../glass.css";
  import TitleBar from "#lib/TitleBar.svelte";
  import Banners from "#lib/Banners.svelte";
  import MainView from "#lib/MainView.svelte";
  import SettingsView from "#lib/SettingsView.svelte";
  import Panels from "#lib/Panels.svelte";
  import Compare from "#lib/Compare.svelte";
  import Welcome from "#lib/Welcome.svelte";
  import WindowToast from "#lib/WindowToast.svelte";
  import Tooltip from "#lib/Tooltip.svelte";
  import { store, SECTIONS, type Panel, type Section } from "#lib/store.svelte.ts";
  import { update, type CheckResult } from "#lib/update.svelte.ts";
  import { tr } from "#lib/tr.ts";
  import { applyLook } from "#lib/prefs.ts";
  import { calm } from "#lib/calm.ts";

  onMount(() => {
    calm();
    // Dev only (vite + mock, for screenshots): open a view / tab / dialog straight from the URL.
    if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
      const q = new URLSearchParams(window.location.search);
      if (q.get("view") === "settings") store.view = "settings";
      const sec = q.get("section");
      if (sec && (SECTIONS as readonly string[]).includes(sec)) store.section = sec as Section;
      const check = q.get("check");
      if (check === "upToDate" || check === "failed" || check === "dev") update.check = check as CheckResult;
      const chosen = q.get("chosen");
      if (chosen) setTimeout(() => chosen.split(",").forEach((id) => store.choose(Number(id), "too")), 250);
      const compared = q.get("compare");
      if (compared) setTimeout(() => store.compare(Number(compared)), 250);
      const panel = q.get("panel");
      if (panel) setTimeout(() => (store.panel = JSON.parse(panel) as Panel), 300);
      const drag = q.get("drag");
      if (drag !== null) setTimeout(() => (store.dragging = true), 300);
    }
    void store.init();
    // The update on offer and how it is going; the tray's "Güncelle · vX" opens Settings > Updates.
    void update.start(() => {
      store.view = "settings";
      store.section = "update";
    });
  });

  $effect(() => {
    applyLook(document.documentElement, store.theme, store.design, store.accent);
    document.documentElement.lang = store.lang;
  });

  /** The window fills the height of the screen (maximised or snapped to a side): square corners, no shadow margin. */
  let docked = $state(false);
  function measure() {
    docked = window.innerHeight >= window.screen.availHeight - 2;
  }
  onMount(measure);

  const app = $derived(store.app);
  /** Something is asked or open over the window: the shortcuts rest. */
  const covered = $derived(!!store.panel || !store.settings?.welcomed);
  const compared = $derived(store.items.find((i) => i.id === store.compared)?.name ?? "");

  function keys(e: KeyboardEvent) {
    if (e.key === "F5" || (e.ctrlKey && (e.key === "r" || e.key === "R"))) return e.preventDefault(); // the page is not a web page
    if (e.key === "Escape" && !covered) {
      if (store.view !== "main") store.view = "main";
      else if (store.selected.size) store.chooseNone();
      return;
    }
    if (!e.ctrlKey || e.altKey || !app) return;
    const k = e.key.toLowerCase();
    if (k === "q") {
      e.preventDefault();
      return void store.win("quit_app");
    }
    if (covered) return;
    if (k === "a" && store.view === "main" && !(e.target as HTMLElement).closest?.("input, textarea")) {
      e.preventDefault();
      return store.chooseAll();
    }
    const act: Record<string, () => void> = {
      o: () => void store.pick(e.shiftKey),
      ",": () => (store.view = store.view === "settings" ? "main" : "settings"),
      enter: () => store.view === "main" && !store.run && void store.start(),
    };
    if (!act[k]) return;
    e.preventDefault();
    act[k]();
  }
  /** Ctrl+V outside a text field adds the copied files or picture. */
  function paste(e: ClipboardEvent) {
    if (!app || covered || (e.target as HTMLElement).closest?.("input, textarea")) return;
    e.preventDefault();
    const items = [...(e.clipboardData?.items ?? [])];
    const picture = items.find((i) => i.kind === "file" && i.type === "image/png")?.getAsFile() ?? null;
    void store.paste(picture);
  }
  /** The browser's own menu has nothing for this window, except in a text field. */
  function context(e: MouseEvent) {
    if (!(e.target as HTMLElement).closest("input, textarea")) e.preventDefault();
  }
</script>

<svelte:window onresize={measure} onkeydown={keys} onpaste={paste} oncontextmenu={context} />

<div class={["shell", "main-window", { docked }]}>
  {#if store.view === "main"}
    <TitleBar />
  {:else}
    <TitleBar title={store.view === "compare" ? compared : tr("settings")} onBack={() => (store.view = "main")} />
  {/if}
  <main>
    {#if !app || !store.settings}
      <div class="loading"><span class="spin big"></span></div>
    {:else}
      <Banners />
      {#if store.view === "settings"}
        <SettingsView />
      {:else if store.view === "compare"}
        <Compare />
      {:else}
        <MainView />
      {/if}
    {/if}
  </main>
  {#if app && store.settings && !store.settings.welcomed}
    <Welcome />
  {:else}
    <Panels />
  {/if}
  <WindowToast />
</div>
<Tooltip />

<style>
  /* A transparent window: the page draws the rounded corners and the shadow itself (Windows 10 has neither for a
     frameless window). The margin is where the window is resized, like the invisible border of a normal window. */
  :global(html),
  :global(body) {
    background: transparent !important;
  }
  .shell {
    position: relative;
    margin: var(--win-margin);
    height: calc(100vh - 2 * var(--win-margin));
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
    border-radius: var(--win-radius);
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--lo) 70%, transparent),
      var(--win-shadow);
  }
  main {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    container: main / inline-size;
  }
  .loading {
    display: grid;
    place-items: center;
    height: 60%;
  }
  .spin.big {
    width: 24px;
    height: 24px;
    border-width: 3px;
  }
</style>
