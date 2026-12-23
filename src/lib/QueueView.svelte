<script lang="ts">
  /**
   * The list of files. Only the rows on screen exist (a folder may hold thousands), so every row is as tall as the
   * next. Empty, it is the place to drop files.
   */
  import Icon from "./Icon.svelte";
  import Row from "./Row.svelte";
  import FileMenu from "./FileMenu.svelte";
  import Select from "./Select.svelte";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import type { Key } from "./i18n";
  import { SORTS, onScreen, type Filter } from "./queue";
  import { size } from "./format";
  import { sums, presetName } from "./choices";

  const ROW = 74;
  let top = $state(0);
  let height = $state(600);
  let list = $state<HTMLElement>();
  let menu = $state<{ x: number; y: number } | null>(null);
  let searching = $state(false);

  const items = $derived(store.shown);
  const range = $derived(onScreen(items.length, top, height, ROW));
  const rows = $derived(items.slice(range[0], range[1]));
  const many = $derived(store.items.length > 12);

  const FILTERS: { id: Filter; key: Key; icon: string }[] = [
    { id: "all", key: "fAll", icon: "list" },
    { id: "image", key: "fImages", icon: "image" },
    { id: "video", key: "fVideos", icon: "video" },
    { id: "audio", key: "fSounds", icon: "music" },
    { id: "trouble", key: "fTrouble", icon: "warning" },
  ];
  const kinds = $derived((["image", "video", "audio"] as const).filter((k) => store.counts[k]).length);
  const filters = $derived(FILTERS.filter((f) => (f.id === "all" ? kinds > 1 || store.counts.trouble : store.counts[f.id] && (kinds > 1 || f.id === "trouble"))));

  /** The files on screen are looked at and reckoned first. */
  let told = "";
  $effect(() => {
    const ids = rows.filter((i) => !i.facts || (!i.guess && i.status === "waiting")).map((i) => i.id);
    const now = ids.join();
    if (!ids.length || now === told) return;
    const t = setTimeout(() => {
      told = now;
      void store.cmd("front", { ids });
    }, 120);
    return () => clearTimeout(t);
  });

  /** The row the arrow keys stand on stays in sight. */
  function reveal(n: number) {
    if (!list || n < 0) return;
    if (n * ROW < list.scrollTop) list.scrollTop = n * ROW;
    else if ((n + 1) * ROW > list.scrollTop + height - 16) list.scrollTop = (n + 1) * ROW - height + 16;
  }
  function key(e: KeyboardEvent) {
    const n = items.findIndex((i) => i.id === store.cursor);
    const go = (to: number) => {
      const at = Math.max(0, Math.min(items.length - 1, to));
      if (!items[at]) return;
      e.preventDefault();
      store.choose(items[at].id, e.shiftKey ? "upto" : "only");
      reveal(at);
    };
    const page = Math.max(1, Math.floor(height / ROW) - 1);
    const steps: Record<string, number> = { ArrowDown: n + 1, ArrowUp: n < 0 ? 0 : n - 1, PageDown: n + page, PageUp: n - page, Home: 0, End: items.length - 1 };
    if (e.key in steps) return go(steps[e.key]);
    const one = items[n];
    if (e.key === "Enter" && one) {
      e.preventDefault();
      if (one.outcome) void store.cmd("open_item", { id: one.id, result: true });
      else if (one.kind !== "audio") store.compare(one.id);
    } else if (e.key === "Delete" && store.chosen.length) {
      e.preventDefault();
      const next = items.slice(n + 1).find((i) => !store.selected.has(i.id));
      void store.remove(store.chosen.filter((i) => i.status !== "working").map((i) => i.id));
      if (next) store.choose(next.id);
    } else if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
      if (!store.chosen.length || !list) return;
      e.preventDefault();
      const r = list.querySelector(`[data-id="${store.cursor}"]`)?.getBoundingClientRect();
      menu = { x: (r?.left ?? 100) + 80, y: (r?.top ?? 100) + 40 };
    }
  }
  export function find(): void {
    if (!store.items.length) return;
    searching = true;
    setTimeout(() => document.getElementById("mc-search")?.focus(), 20);
  }
  const collapsed = $derived(!!store.settings?.left_panel_collapsed);
  const words = $derived(store.settings ? sums(store.settings, store.lang) : null);
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.ctrlKey && e.key.toLowerCase() === "f" && store.view === "main") {
      e.preventDefault();
      find();
    }
  }}
/>

<section class="queue">
  <div class="tools">
    <button class="btn" onclick={() => store.pick(false)}><Icon name="plus" size={15} />{tr("addFiles")}</button>
    <button class="btn" onclick={() => store.pick(true)}><Icon name="folder" size={15} />{tr("addFolder")}</button>
    {#if store.adding}<span class="spin" {@attach tip(() => tr("adding"))}></span>{/if}
    <span class="grow"></span>
    {#if searching || store.search}
      <label class="search">
        <Icon name="search" size={14} />
        <input
          id="mc-search"
          bind:value={store.search}
          placeholder={tr("search")}
          aria-label={tr("search")}
          spellcheck="false"
          onblur={() => !store.search && (searching = false)}
          onkeydown={(e) => {
            if (e.key !== "Escape") return;
            e.stopPropagation();
            store.search = "";
            searching = false;
          }}
        />
        {#if store.search}<button aria-label={tr("close")} onclick={() => (store.search = "")}><Icon name="x" size={12} /></button>{/if}
      </label>
    {:else if many}
      <button class="icon-btn" {@attach tip(() => `${tr("search")} (Ctrl+F)`)} aria-label={tr("search")} onclick={find}><Icon name="search" size={15} /></button>
    {/if}
    {#if store.items.length > 1}
      <Select small value={store.sort} choices={SORTS.map((s) => ({ value: s, label: tr(`sort_${s}` as Key) }))} label={tr("sort")} onchange={(v) => (store.sort = v)} />
    {/if}
    {#if store.items.length}
      <button class="icon-btn" {@attach tip(() => tr("clearAll"))} aria-label={tr("clearAll")} onclick={() => store.cmd("clear", { finished: false })}><Icon name="trash" size={15} /></button>
    {/if}
    {#if collapsed}
      <button class="btn show" {@attach tip(() => tr("panelShow"))} onclick={() => store.set({ left_panel_collapsed: false })}>
        <Icon name="sliders" size={15} />{presetName(store.app?.profile ?? "", store.app?.presets ?? [], store.lang)}{#if words && store.app?.profile !== store.settings?.quality_level}<small>{words.quality}</small>{/if}
      </button>
    {/if}
  </div>

  {#if filters.length}
    <div class="filters" role="radiogroup" aria-label={tr("filter")}>
      {#each filters as f (f.id)}
        <button role="radio" aria-checked={store.filter === f.id} class={{ on: store.filter === f.id, bad: f.id === "trouble" }} onclick={() => (store.filter = f.id)}><Icon name={f.icon} size={13} />{tr(f.key)}<b>{store.counts[f.id]}</b></button>
      {/each}
    </div>
  {/if}

  {#if !store.items.length}
    <button class={["drop", { over: store.dragging }]} onclick={() => store.pick(false)}>
      <span class="art" aria-hidden="true">
        <i class="a"><Icon name="image" size={30} /></i>
        <i class="b"><Icon name="video" size={34} /></i>
        <i class="c"><Icon name="music" size={30} /></i>
      </span>
      <b>{tr("dropTitle")}</b>
      <span class="hint">{tr("dropHint")}</span>
      <span class="types">JPEG · PNG · HEIC · WebP · AVIF · JPEG XL · MP4 · MOV · MKV · GIF · MP3 · FLAC…</span>
      {#if store.app && store.app.saved.files > 0}
        <span class="so-far"><Icon name="sparkle" size={14} />{trf("savedSoFar", { size: size(store.app.saved.bytes, store.lang), n: store.app.saved.files.toLocaleString(store.lang === "tr" ? "tr-TR" : "en-GB") })}</span>
      {/if}
    </button>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="list"
      bind:this={list}
      bind:clientHeight={height}
      role="listbox"
      aria-multiselectable="true"
      aria-label={tr("listTitle")}
      tabindex="0"
      onscroll={() => {
        top = list?.scrollTop ?? 0;
        menu = null;
      }}
      onkeydown={key}
      onpointerdown={(e) => e.target === e.currentTarget && store.chooseNone()}
    >
      <div class="tall" style:height="{items.length * ROW}px" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && store.chooseNone()}>
        {#each rows as i, n (i.id)}
          <div class="slot" style:top="{(range[0] + n) * ROW}px"><Row {i} onmenu={(x, y) => (menu = { x, y })} /></div>
        {/each}
      </div>
      {#if !items.length}<p class="none">{tr("noMatch")}</p>{/if}
    </div>
  {/if}

  {#if store.dragging && store.items.length}
    <div class="over" aria-hidden="true"><span><Icon name="plus" size={22} />{tr("dropMore")}</span></div>
  {/if}
</section>

{#if menu && store.chosen.length}
  {#key menu}<FileMenu x={menu.x} y={menu.y} onclose={() => (menu = null)} />{/key}
{/if}

<style>
  .queue {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
    container: list / inline-size;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
    min-height: 34px;
  }
  .grow {
    flex: 1;
  }
  .show small {
    font-weight: 400;
    color: var(--muted);
  }
  .search {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 32px;
    width: 190px;
    padding: 0 8px 0 11px;
    border-radius: 11px;
    box-shadow: var(--inset-sm);
    color: var(--muted);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
  }
  .search button {
    display: grid;
    background: transparent;
    color: var(--muted);
    padding: 3px;
  }
  .filters {
    display: flex;
    gap: 6px;
    flex: none;
    flex-wrap: wrap;
  }
  .filters button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 27px;
    padding: 0 11px;
    border-radius: 14px;
    background: transparent;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
  .filters button:hover:not(.on) {
    color: var(--text);
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }
  .filters button.on {
    color: var(--text);
    box-shadow: var(--inset-sm);
  }
  .filters button.on :global(svg) {
    color: var(--accent-text);
  }
  .filters .bad,
  .filters .bad.on :global(svg) {
    color: var(--bad-text);
  }
  .filters b {
    font-size: 11px;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    opacity: 0.8;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin: -6px -8px -6px -10px;
    padding: 6px 6px 6px 10px;
    outline: none;
    scrollbar-gutter: stable;
    mask-image: linear-gradient(to bottom, transparent, #000 7px, #000 calc(100% - 16px), transparent);
  }
  .tall {
    position: relative;
  }
  .slot {
    position: absolute;
    left: 0;
    right: 0;
    height: 62px;
  }
  .none {
    padding: 40px 0;
    text-align: center;
    color: var(--muted);
  }
  .drop {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 9px;
    border-radius: 22px;
    background: transparent;
    box-shadow: var(--inset);
    transition: box-shadow 0.2s;
  }
  .drop.over {
    box-shadow:
      var(--inset),
      inset 0 0 0 3px color-mix(in srgb, var(--accent) 75%, transparent);
  }
  .drop > b {
    font-size: 18px;
    font-weight: 650;
    margin-top: 12px;
  }
  .hint {
    color: var(--muted);
    font-size: 13px;
  }
  .types {
    margin-top: 6px;
    font-size: 11.5px;
    color: var(--muted);
    opacity: 0.85;
  }
  .so-far {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
    padding: 7px 15px;
    border-radius: 16px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ok-text);
    box-shadow: var(--raised-sm);
  }
  .art {
    display: flex;
    align-items: flex-end;
    gap: 14px;
  }
  .art i {
    display: grid;
    place-items: center;
    width: 66px;
    height: 66px;
    border-radius: 20px;
    color: var(--accent-text);
    box-shadow: var(--raised);
    transition: translate 0.25s ease;
  }
  .art .b {
    width: 80px;
    height: 80px;
    border-radius: 24px;
  }
  .drop:hover .a,
  .over .a {
    translate: 9px 3px;
  }
  .drop:hover .c,
  .over .c {
    translate: -9px 3px;
  }
  .drop:hover .b,
  .over .b {
    translate: 0 -4px;
  }
  .over:not(.drop) {
    position: absolute;
    inset: 44px 0 0;
    z-index: 5;
    display: grid;
    place-items: center;
    border-radius: 18px;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    box-shadow: inset 0 0 0 3px color-mix(in srgb, var(--accent) 75%, transparent);
    pointer-events: none;
  }
  .over span {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 12px 20px;
    border-radius: 16px;
    font-size: 15px;
    font-weight: 650;
    color: var(--on-accent);
    background: var(--accent-fill);
  }
</style>
