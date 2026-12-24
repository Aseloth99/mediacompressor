<script lang="ts">
  /**
   * The right-click menu of the chosen files: look at them, cut, exceptions for only these files, their results. The
   * lists ("Şuna Çevir", "Boyut", "Kalite") open in place, as in the tray menu.
   */
  import Icon from "./Icon.svelte";
  import type { ImageFormat, Item, Level, Make, Overrides } from "./api";
  import { store } from "./store.svelte";
  import { frame } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import type { Key } from "./i18n";
  import { edgeName, formatName } from "./queue";
  import { FILM_EDGES, PHOTO_EDGES } from "./choices";

  let { x, y, onclose }: { x: number; y: number; onclose: () => void } = $props();

  const files = $derived(store.chosen);
  const one = $derived<Item | null>(files.length === 1 ? files[0] : null);
  const ids = $derived(files.map((i) => i.id));
  /** Exceptions are for files that wait (a finished one can be made again). */
  const free = $derived(files.filter((i) => i.status !== "working"));
  const all = (k: Item["kind"]) => files.length > 0 && files.every((i) => i.kind === k);
  const photos = $derived(all("image"));
  const films = $derived(all("video"));
  const results = $derived(files.filter((i) => i.outcome));
  const waiting = $derived(files.filter((i) => i.status === "waiting"));
  const ended = $derived(files.filter((i) => !["waiting", "working"].includes(i.status)));
  const changed = $derived(files.some((i) => i.overrides));

  let sub = $state<"make" | "size" | "level" | null>(null);
  const flip = (s: typeof sub) => (sub = sub === s ? null : s);

  /** The value all chosen files share, undefined when they differ or have none. */
  function common<K extends keyof Overrides>(k: K): Overrides[K] | undefined {
    const v = files[0]?.overrides?.[k];
    return files.every((i) => i.overrides?.[k] === v) ? v : undefined;
  }
  function change(c: Parameters<typeof store.except>[1]) {
    void store.except(free.map((i) => i.id), c);
    onclose();
  }
  function run(f: () => unknown) {
    onclose();
    void f();
  }

  let el = $state<HTMLElement>();
  let size = $state({ w: 0, h: 0 });
  const place = $derived.by(() => {
    const f = frame();
    return { left: Math.max(f.left + 6, Math.min(x, f.right - size.w - 8)), top: Math.max(f.top + 6, Math.min(y, f.bottom - size.h - 8)) };
  });
  $effect(() => el?.focus());

  function key(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      return onclose();
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const list = [...(el?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    list[(at + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length]?.focus();
  }
  const MAKES: { id: Make; key: Key; icon: string }[] = [
    { id: "video", key: "makeVideo", icon: "video" },
    { id: "audio", key: "makeAudio", icon: "music" },
    { id: "webp", key: "makeWebp", icon: "image" },
    { id: "gif", key: "makeGif", icon: "image" },
  ];
  const FORMATS: ImageFormat[] = ["original", "jpeg", "webp", "avif", "jxl", "png"];
  const LEVELS: { id: Level; key: Key }[] = [
    { id: "small", key: "levelSmall" },
    { id: "balanced", key: "levelBalanced" },
    { id: "max", key: "levelMax" },
  ];
  const edgeKey = $derived(photos ? "imageEdge" : "videoEdge") as "imageEdge" | "videoEdge";
</script>

<svelte:window onpointerdown={(e) => !(e.target as Element).closest?.(".filemenu") && onclose()} onblur={onclose} onresize={onclose} />

{#snippet head(id: "make" | "size" | "level", icon: string, text: string)}
  <button role="menuitem" aria-expanded={sub === id} onclick={() => flip(id)}><Icon name={icon} size={15} hued /><span>{text}</span><i class={["chev", { open: sub === id }]}><Icon name="down" size={13} /></i></button>
{/snippet}
{#snippet pick(on: boolean, text: string, act: () => void)}
  <button class="sub" role="menuitemradio" aria-checked={on} onclick={act}><span>{text}</span>{#if on}<i class="chev"><Icon name="check" size={13} /></i>{/if}</button>
{/snippet}

<div bind:this={el} class="ctx filemenu" role="menu" tabindex="-1" aria-label={tr("more")} style:left="{place.left}px" style:top="{place.top}px" bind:offsetWidth={null, (w) => (size.w = w ?? 0)} bind:offsetHeight={null, (h) => (size.h = h ?? 0)} onkeydown={key}>
  {#if files.length > 1}<p class="many">{trf("chosen", { n: files.length })}</p>{/if}
  {#if one && one.kind !== "audio" && one.make !== "audio"}
    <button role="menuitem" onclick={() => run(() => store.compare(one.id))}><Icon name="compare" size={15} hued /><span>{tr("compare")}</span></button>
  {/if}
  {#if one && one.kind !== "image" && one.facts?.seconds && one.ext !== "gif"}
    <button role="menuitem" disabled={one.status === "working"} onclick={() => run(() => (store.panel = { kind: "trim", id: one.id }))}><Icon name="cut" size={15} hued /><span>{tr("trim")}</span></button>
  {/if}
  {#if waiting.length && store.totals.waiting > waiting.length && !store.run}
    <button role="menuitem" onclick={() => run(() => store.start(waiting.map((i) => i.id)))}><Icon name="play" size={15} hued /><span>{tr("startThese")}</span></button>
  {/if}
  {#if ended.length}
    <button role="menuitem" onclick={() => run(() => store.cmd("again", { ids: ended.map((i) => i.id) }))}><Icon name="refresh" size={15} hued /><span>{tr("makeAgain")}</span></button>
  {/if}

  {#if photos || films}
    <hr />
    {@render head("make", "swap", tr("makeInto"))}
    {#if sub === "make"}
      {#if photos}
        {#each FORMATS as f (f)}{@render pick(common("imageFormat") === f, f === "original" ? tr("sameFormat") : formatName(f), () => change({ imageFormat: f }))}{/each}
      {:else}
        {#each MAKES as m (m.id)}{@render pick(common("make") === m.id, tr(m.key), () => change({ make: m.id }))}{/each}
      {/if}
    {/if}
    {@render head("size", "resize", tr("resolution"))}
    {#if sub === "size"}
      {@render pick(common(edgeKey) === null, tr("sameSize"), () => change({ [edgeKey]: null }))}
      {#each photos ? PHOTO_EDGES : FILM_EDGES as e (e)}{@render pick(common(edgeKey) === e, photos ? `${e} px` : edgeName(e), () => change({ [edgeKey]: e }))}{/each}
      {@render pick(false, tr("customSize"), () => run(() => (store.panel = { kind: "pixels", ids: free.map((i) => i.id) })))}
    {/if}
    {@render head("level", "gauge", tr("quality"))}
    {#if sub === "level"}
      {#each LEVELS as l (l.id)}{@render pick(common("level") === l.id, tr(l.key), () => change({ level: l.id }))}{/each}
    {/if}
    {#if films}
      {const silent = $derived(common("removeAudio") ?? store.settings?.remove_audio ?? false)}
      <button role="menuitemcheckbox" aria-checked={silent} onclick={() => change({ removeAudio: !silent })}><Icon name="mute" size={15} hued /><span>{tr("removeAudio")}</span>{#if silent}<i class="chev"><Icon name="check" size={13} /></i>{/if}</button>
    {/if}
  {/if}
  {#if changed}
    <button role="menuitem" onclick={() => change({ videoEdge: "unset", imageEdge: "unset", fps: "unset", removeAudio: "unset", trim: "unset", make: "unset", imageFormat: "unset", level: "unset" })}><Icon name="undo" size={15} hued /><span>{tr("noExceptions")}</span></button>
  {/if}

  <hr />
  {#if results.length}
    {#if one}
      <button role="menuitem" onclick={() => run(() => store.cmd("open_item", { id: one.id, result: true }))}><Icon name="external" size={15} hued /><span>{tr("openResult")}</span></button>
      <button role="menuitem" onclick={() => run(() => store.cmd("show_item", { id: one.id, result: true }))}><Icon name="folder" size={15} hued /><span>{tr("showResult")}</span></button>
    {/if}
    <button role="menuitem" onclick={() => run(() => store.copyResults(results.map((i) => i.id)))}><Icon name="copy" size={15} hued /><span>{tr(results.length > 1 ? "copyResults" : "copyResult")}</span></button>
  {/if}
  {#if one}
    <button role="menuitem" onclick={() => run(() => store.cmd("open_item", { id: one.id, result: false }))}><Icon name="eye" size={15} hued /><span>{tr("openOriginal")}</span></button>
    {#if !results.length}<button role="menuitem" onclick={() => run(() => store.cmd("show_item", { id: one.id, result: false }))}><Icon name="folder" size={15} hued /><span>{tr("showOriginal")}</span></button>{/if}
  {/if}
  <button role="menuitem" class="danger" onclick={() => run(() => store.remove(ids))}><Icon name="x" size={15} hued /><span>{tr("removeItem")}</span></button>
</div>

<style>
  .filemenu {
    position: fixed;
    z-index: 60;
    min-width: 216px;
    max-height: calc(100vh - 40px);
    overflow-y: auto;
    outline: none;
  }
  .filemenu button span {
    flex: 1;
    text-align: left;
  }
  .many {
    padding: 5px 12px 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--muted);
  }
  .sub {
    padding-left: 36px !important;
  }
  .chev {
    display: grid;
    transition: rotate 0.15s;
  }
  .chev.open {
    rotate: 180deg;
  }
</style>
