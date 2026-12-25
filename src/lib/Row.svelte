<script lang="ts">
  /** One file of the list: its picture, what it is, how small it gets (or got), and what can be done with it. */
  import Icon from "./Icon.svelte";
  import type { Item } from "./api";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import { percent, pctText, size } from "./format";
  import { exceptions, factsText, resultOf, stateText } from "./queue";

  let { i, onmenu }: { i: Item; onmenu: (x: number, y: number) => void } = $props();

  const lang = $derived(store.lang);
  const now = $derived(stateText(i, lang));
  const facts = $derived(factsText(i, lang));
  const result = $derived(resultOf(i));
  const tags = $derived(exceptions(i.overrides, lang));
  const working = $derived(i.status === "working");
  const finished = $derived(i.status === "done" || i.status === "kept" || i.status === "skipped");
  const chosen = $derived(store.selected.has(i.id));
  const ICON = { image: "image", video: "video", audio: "music" } as const;
  let blank = $state(false);
  /** Nothing to look at in a sound. */
  const looks = $derived(i.kind !== "audio" && i.make !== "audio" && !i.facts?.offline && i.trouble?.key !== "damaged");

  function click(e: MouseEvent) {
    if ((e.target as Element).closest("button")) return;
    store.choose(i.id, e.ctrlKey || e.metaKey ? "too" : e.shiftKey ? "upto" : "only");
  }
  function open(e: MouseEvent) {
    if ((e.target as Element).closest("button")) return;
    if (looks && !finished) store.compare(i.id);
    else void store.cmd("open_item", { id: i.id, result: finished });
  }
  function menu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (!chosen) store.choose(i.id);
    onmenu(e.clientX, e.clientY);
  }
  function menuHere(e: MouseEvent) {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    if (!chosen) store.choose(i.id);
    onmenu(r.right, r.bottom + 4);
  }
  /** Finished files can be dragged into another program (a chat, a mail). */
  function drag(e: DragEvent) {
    e.preventDefault();
    if (i.outcome) void store.cmd("drag_results", { ids: chosen ? store.chosen.filter((x) => x.outcome).map((x) => x.id) : [i.id] });
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class={["row", { chosen, working, at: store.cursor === i.id }]}
  role="option"
  tabindex="-1"
  aria-selected={chosen}
  data-id={i.id}
  draggable={!!i.outcome}
  ondragstart={drag}
  onclick={click}
  ondblclick={open}
  oncontextmenu={menu}
>
  <span class="thumb {i.kind}">
    {#if blank || !store.app?.media || i.facts?.offline}
      <Icon name={ICON[i.kind]} size={20} />
    {:else}
      <img src="{store.app.media}/small/{i.id}" alt="" decoding="async" draggable="false" onerror={() => (blank = true)} />
      {#if i.kind === "video"}<i class="film" aria-hidden="true"><Icon name="play" size={9} /></i>{/if}
    {/if}
    {#if i.status === "done"}<i class="ok" aria-hidden="true"><Icon name="check" size={11} /></i>{/if}
    {#if i.status === "failed"}<i class="ok bad" aria-hidden="true"><Icon name="x" size={11} /></i>{/if}
  </span>

  <div class="what">
    <div class="name"><b {@attach tip(() => i.path)}>{i.name}</b>{#each tags as t (t)}<span class="tag">{t}</span>{/each}</div>
    <p class={now.text ? `tone-${now.tone || "none"}` : ""}>{now.text || facts || "…"}</p>
  </div>

  <div class="sizes">
    <div class="nums">
      <span class="was">{size(i.bytes, lang)}</span>
      {#if result}
        <Icon name="arrow" size={12} />
        <b class={{ sure: result.sure }}>{result.sure ? "" : "≈ "}{size(result.bytes, lang)}</b>
      {:else if i.guessing}
        <span class="spin" {@attach tip(() => tr("guessing"))}></span>
      {/if}
    </div>
    <span class="meter" aria-hidden="true"><i class={{ sure: result?.sure, none: !result }} style:width="{result ? Math.max(3, Math.min(100, (result.bytes / Math.max(1, i.bytes)) * 100)) : 100}%"></i></span>
  </div>
  <span class={["pct", { sure: result?.sure, zero: result?.saved === 0 }]} {@attach tip(() => (result ? (result.saved ? trf(result.sure ? "savedTip" : "savesTip", { size: size(i.bytes - result.bytes, lang) }) : tr("noGainTip")) : undefined))}>
    {result ? (result.saved ? `−${pctText(result.saved, lang)}` : "=") : ""}
  </span>

  <div class="acts">
    {#if working}
      <button class="icon-btn flat" {@attach tip(() => tr("stopItem"))} aria-label={tr("stopItem")} onclick={() => store.cmd("stop_item", { id: i.id })}><Icon name="stop" size={14} /></button>
    {:else if i.status === "failed" || i.status === "stopped"}
      <button class="icon-btn flat" {@attach tip(() => tr("again"))} aria-label={tr("again")} onclick={() => store.cmd("again", { ids: [i.id] })}><Icon name="refresh" size={14} /></button>
    {:else if finished}
      <button class="icon-btn flat" {@attach tip(() => tr("showResult"))} aria-label={tr("showResult")} onclick={() => store.cmd("show_item", { id: i.id, result: true })}><Icon name="folder" size={14} /></button>
    {:else if looks}
      <button class="icon-btn flat" {@attach tip(() => tr("compareTip"))} aria-label={tr("compare")} onclick={() => store.compare(i.id)}><Icon name="compare" size={15} /></button>
    {/if}
    <button class="icon-btn flat" {@attach tip(() => tr("more"))} aria-label={tr("more")} onclick={menuHere}><Icon name="more" size={14} /></button>
    {#if !working}<button class="icon-btn flat" {@attach tip(() => tr("removeItem"))} aria-label={tr("removeItem")} onclick={() => store.remove([i.id])}><Icon name="x" size={14} /></button>{/if}
  </div>

  {#if working}<span class={["line", { wait: i.done <= 0 }]} role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={percent(i.done)}><i style:width="{i.done * 100}%"></i></span>{/if}
</div>

<style>
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 13px;
    height: 62px;
    padding: 0 8px 0 8px;
    border-radius: 14px;
    box-shadow: var(--raised-sm);
    overflow: hidden;
    cursor: default;
    outline: none;
  }
  .row.chosen {
    box-shadow:
      var(--raised-sm),
      inset 0 0 0 2px color-mix(in srgb, var(--accent) 65%, transparent);
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  .thumb {
    position: relative;
    flex: none;
    width: 46px;
    height: 46px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    color: var(--muted);
    box-shadow: var(--inset-sm);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: inherit;
  }
  .film {
    position: absolute;
    left: 4px;
    bottom: 4px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    color: #fff;
    background: rgba(0, 0, 0, 0.58);
  }
  .ok {
    position: absolute;
    right: -4px;
    top: -4px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    color: #fff;
    background: #1f8a45;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.35);
  }
  .ok.bad {
    background: #c93a32;
  }
  .what {
    flex: 1;
    min-width: 0;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }
  .name b {
    min-width: 40px;
    font-size: 13px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    flex: none;
    padding: 1px 7px;
    border-radius: 7px;
    font-size: 10.5px;
    font-weight: 650;
    white-space: nowrap;
    color: var(--accent-text);
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
  p {
    margin-top: 3px;
    font-size: 11.5px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  p.tone-ok {
    color: var(--ok-text);
  }
  p.tone-warn {
    color: var(--warn-text);
  }
  p.tone-bad {
    color: var(--bad-text);
  }
  p.tone-accent {
    color: var(--accent-text);
  }
  .sizes {
    flex: none;
    width: 152px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .nums {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 5px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .nums .was,
  .nums :global(svg) {
    color: var(--muted);
  }
  .nums b {
    font-weight: 650;
  }
  .nums b.sure {
    color: var(--ok-text);
  }
  .meter {
    height: 5px;
    border-radius: 3px;
    box-shadow: var(--inset-sm);
    overflow: hidden;
  }
  .meter i {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: color-mix(in srgb, var(--accent) 70%, transparent);
    transition: width 0.35s ease;
  }
  .meter i.sure {
    background: var(--ok);
  }
  .meter i.none {
    background: color-mix(in srgb, var(--text) 13%, transparent);
  }
  .pct {
    flex: none;
    width: 46px;
    text-align: right;
    font-size: 13px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    color: var(--accent-text);
  }
  .pct.sure {
    color: var(--ok-text);
  }
  .pct.zero {
    color: var(--muted);
  }
  .acts {
    flex: none;
    display: flex;
    gap: 2px;
    width: 96px;
    justify-content: flex-end;
  }
  .flat {
    width: 30px;
    height: 30px;
    box-shadow: none;
    background: transparent;
    color: var(--muted);
  }
  .flat:hover:not(:disabled) {
    color: var(--text);
    background: color-mix(in srgb, var(--text) 8%, transparent);
    box-shadow: none;
  }
  .line {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 3px;
    background: color-mix(in srgb, var(--text) 8%, transparent);
  }
  .line i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.3s linear;
  }
  .line.wait i {
    width: 30% !important;
    animation: run 1.3s ease-in-out infinite;
  }
  :global(:root[data-calm]) .line.wait i {
    animation-timing-function: steps(16);
  }
  @keyframes run {
    from {
      translate: -100% 0;
    }
    to {
      translate: 340% 0;
    }
  }
  @container list (max-width: 620px) {
    .tag ~ .tag {
      display: none;
    }
    .sizes {
      width: 128px;
    }
    .acts {
      width: 64px;
    }
    .acts button:last-child:nth-child(3) {
      display: none;
    }
  }
</style>
