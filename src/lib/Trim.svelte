<script lang="ts">
  /** "Kırp": the part of a film or a sound that is kept. The two handles show the picture they stand on. */
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Dialog from "./Dialog.svelte";
  import type { Item } from "./api";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";
  import { clock, parseClock } from "./format";

  let { item }: { item: Item } = $props();
  const { total, had } = untrack(() => ({ total: item.facts?.seconds ?? 0, had: item.overrides?.trim ?? null }));
  const film = $derived(item.kind === "video");
  const PICTURES = 12;
  let a = $state(had?.start ?? 0);
  let b = $state(had?.end ?? total);
  /** The handle whose picture is shown. */
  let on = $state<"a" | "b">("a");
  let strip = $state<HTMLElement>();
  const url = (seconds: number, edge: number) => `${store.app?.media}/frame/${item.id}/${Math.round(seconds * 1000)}/${edge}`;

  /** The big picture follows the handle, but not every pixel of the way. */
  let seen = $state(untrack(() => a));
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    // the very end has no picture of its own
    const at = on === "a" ? a : Math.max(0, Math.min(b, total - 0.1));
    clearTimeout(timer);
    timer = setTimeout(() => (seen = at), 110);
    return () => clearTimeout(timer);
  });

  const MIN = 0.2;
  function set(which: "a" | "b", v: number) {
    on = which;
    const at = Math.round(v * 10) / 10;
    if (which === "a") a = Math.max(0, Math.min(at, b - MIN));
    else b = Math.min(total, Math.max(at, a + MIN));
  }
  let held: "a" | "b" | null = null;
  function at(e: PointerEvent): number {
    const r = strip!.getBoundingClientRect();
    return ((e.clientX - r.left) / r.width) * total;
  }
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    const v = at(e);
    held = Math.abs(v - a) <= Math.abs(v - b) ? "a" : "b";
    strip!.setPointerCapture(e.pointerId);
    set(held, v);
  }
  function key(e: KeyboardEvent, which: "a" | "b") {
    const step = e.shiftKey ? 1 : e.ctrlKey ? 10 : 0.1;
    const d = e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0;
    if (!d) return;
    e.preventDefault();
    set(which, (which === "a" ? a : b) + d);
  }
  let typed = $state<{ which: "a" | "b"; text: string } | null>(null);
  function write() {
    if (!typed) return;
    const v = parseClock(typed.text);
    if (v !== null) set(typed.which, v);
    typed = null;
  }
  const whole = $derived(a <= 0.05 && b >= total - 0.05);
  const close = () => (store.panel = null);
  async function save() {
    close();
    await store.except([item.id], { trim: whole ? "unset" : { start: a, end: b, total } });
  }
</script>

{#snippet time(which: "a" | "b", label: string)}
  <label class={["time", { on: on === which }]}>
    <span>{label}</span>
    <input
      class="field"
      value={typed?.which === which ? typed.text : clock(which === "a" ? a : b, store.lang)}
      spellcheck="false"
      onfocus={(e) => {
        on = which;
        typed = { which, text: e.currentTarget.value };
      }}
      oninput={(e) => (typed = { which, text: e.currentTarget.value })}
      onblur={write}
      onkeydown={(e) => e.key === "Enter" && (write(), e.currentTarget.blur())}
    />
  </label>
{/snippet}

<Dialog title={tr("trim")} icon="cut" size="big" onClose={close}>
  {#if film}
    <div class="picture">
      {#key seen}<img src={url(seen, 720)} alt="" draggable="false" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />{/key}
      <span class="stamp">{clock(on === "a" ? a : b, store.lang)}</span>
    </div>
  {/if}
  <div class={["strip", { sound: !film }]} bind:this={strip} role="presentation" onpointerdown={down} onpointermove={(e) => held && set(held, at(e))} onpointerup={() => (held = null)} onlostpointercapture={() => (held = null)}>
    <div class="pics" aria-hidden="true">
      {#if film}
        {#each Array.from({ length: PICTURES }, (_, n) => ((n + 0.5) / PICTURES) * total) as s (s)}<img src={url(s, 160)} alt="" draggable="false" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />{/each}
      {:else}
        {#each { length: 90 } as _, n}<i style:height="{28 + Math.abs(Math.sin(n * 1.7) * 38 + Math.sin(n * 0.53) * 30)}%"></i>{/each}
      {/if}
    </div>
    <span class="away" style:left="0" style:width="{(a / total) * 100}%"></span>
    <span class="away" style:right="0" style:width="{(1 - b / total) * 100}%"></span>
    <span class="keep" style:left="{(a / total) * 100}%" style:width="{((b - a) / total) * 100}%"></span>
    {#each ["a", "b"] as const as w (w)}
      <button class={["handle", w]} style:left="{((w === 'a' ? a : b) / total) * 100}%" role="slider" aria-label={tr(w === "a" ? "trimStart" : "trimEnd")} aria-valuemin={0} aria-valuemax={total} aria-valuenow={w === "a" ? a : b} aria-valuetext={clock(w === "a" ? a : b, store.lang)} onfocus={() => (on = w)} onkeydown={(e) => key(e, w)}><i></i></button>
    {/each}
  </div>
  <div class="times">
    {@render time("a", tr("trimStart"))}
    <span class="len">{whole ? tr("trimWhole") : trf("trimKept", { t: clock(b - a, store.lang) })}</span>
    {@render time("b", tr("trimEnd"))}
  </div>
  {#snippet actions()}
    {#if !whole}<button class="btn left" onclick={() => ([a, b] = [0, total])}><Icon name="undo" size={14} />{tr("trimNone")}</button>{/if}
    <button class="btn" onclick={close}>{tr("cancel")}</button>
    <button class="btn primary" onclick={save}><Icon name="check" size={15} />{tr("apply")}</button>
  {/snippet}
</Dialog>

<style>
  .picture {
    position: relative;
    height: 330px;
    border-radius: 14px;
    overflow: hidden;
    background: #161616;
    display: grid;
    place-items: center;
  }
  .picture img {
    max-width: 100%;
    max-height: 330px;
  }
  .stamp {
    position: absolute;
    left: 50%;
    bottom: 10px;
    translate: -50% 0;
    padding: 3px 11px;
    border-radius: 11px;
    color: #fff;
    background: rgba(0, 0, 0, 0.62);
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .strip {
    position: relative;
    height: 58px;
    margin: 4px 10px 0;
    touch-action: none;
    cursor: ew-resize;
  }
  .pics {
    position: absolute;
    inset: 0;
    display: flex;
    overflow: hidden;
    border-radius: 10px;
    background: #161616;
  }
  .pics img {
    flex: 1;
    min-width: 0;
    height: 100%;
    object-fit: cover;
  }
  .sound .pics {
    align-items: center;
    gap: 2px;
    padding: 0 4px;
    background: transparent;
    box-shadow: var(--inset-sm);
  }
  .sound .pics i {
    flex: 1;
    border-radius: 2px;
    background: color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .away {
    position: absolute;
    top: 0;
    bottom: 0;
    background: color-mix(in srgb, var(--dim) 72%, transparent);
  }
  .strip {
    --dim: #e0e0e0;
  }
  :global(:root[data-theme="dark"]) .strip {
    --dim: #202020;
  }
  .keep {
    position: absolute;
    top: 0;
    bottom: 0;
    border-block: 3px solid var(--accent);
    pointer-events: none;
  }
  .handle {
    position: absolute;
    top: -3px;
    bottom: -3px;
    width: 14px;
    margin-left: -7px;
    padding: 0;
    border-radius: 6px;
    background: var(--accent-fill);
    display: grid;
    place-items: center;
    cursor: ew-resize;
    box-shadow: 0 1px 5px rgba(0, 0, 0, 0.35);
  }
  .handle i {
    width: 2px;
    height: 18px;
    border-radius: 1px;
    background: var(--on-accent);
    opacity: 0.75;
  }
  .times {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
    margin-top: 6px;
  }
  .time {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .time.on {
    color: var(--accent-text);
  }
  .time .field {
    width: 108px;
    text-align: center;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  .time:last-child {
    text-align: right;
  }
  .len {
    padding-bottom: 9px;
    font-size: 12.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .left {
    margin-right: auto;
  }
</style>
