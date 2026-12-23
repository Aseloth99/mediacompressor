<script lang="ts">
  /**
   * The bar at the bottom: what the list is and will be, with "Başlat"; while a run is on, how far it is; afterwards
   * what it saved.
   */
  import Icon from "./Icon.svelte";
  import Select from "./Select.svelte";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import type { After } from "./api";
  import { duration, percent, percentSaved, pctText, size } from "./format";
  import { runWords } from "./queue";

  const lang = $derived(store.lang);
  const t = $derived(store.totals);
  const r = $derived(store.run);
  const last = $derived(store.lastOpen && !r ? store.last : null);
  const saved = $derived(t.guess === null ? 0 : percentSaved(t.waitingBytes, t.guess));
  const words = $derived(last ? runWords(last, lang) : null);
  const won = $derived(last ? Math.max(0, last.before - last.after) : 0);
  const made = $derived(store.items.filter((i) => i.outcome && i.status === "done"));
  const step = $derived(r ? r.soFar.done + r.soFar.kept + r.soFar.skipped + r.soFar.failed + r.soFar.stopped : 0);
  const wonNow = $derived(r ? Math.max(0, r.soFar.before - r.soFar.after) : 0);
  const AFTER: After[] = ["nothing", "sleep", "shutdown"];
  const AFTER_KEY = { nothing: "afterNothing", sleep: "afterSleep", shutdown: "afterShutdown" } as const;
</script>

{#if store.items.length}
  <footer class={["card bar", { running: r, ended: last }]}>
    {#if r}
      <span class="ring" style:--p="{r.done * 360}deg" aria-hidden="true"><b>{pctText(percent(r.done), lang)}</b></span>
      <div class="mid">
        <b class="big">{r.stopping ? tr("stopping") : r.paused ? tr("paused") : trf("running", { n: Math.min(r.soFar.files, step + 1), all: r.soFar.files })}</b>
        <p>
          {[r.left !== null && !r.paused ? trf("timeLeft", { t: duration(r.left, lang) }) : "", wonNow ? trf("wonNow", { size: size(wonNow, lang) }) : "", r.soFar.failed ? trf("failedNow", { n: r.soFar.failed }) : ""].filter(Boolean).join(" · ") || tr("reckoning")}
        </p>
        <span class={["bar-track", { still: r.paused }]} role="progressbar" aria-label={tr("progress")} aria-valuemin="0" aria-valuemax="100" aria-valuenow={percent(r.done)}><span class="bar-fill" style:width="{r.done * 100}%"></span></span>
      </div>
      {@render after()}
      <button class="btn" disabled={r.stopping} onclick={() => store.cmd("pause", { on: !r.paused })}><Icon name={r.paused ? "play" : "pause"} size={15} />{tr(r.paused ? "resume" : "pause")}</button>
      <button class="btn danger" disabled={r.stopping} onclick={() => (store.panel = { kind: "stop" })}><Icon name="stop" size={14} />{tr("stop")}</button>
    {:else if last && words}
      <span class="mark tone-{words.tone || 'none'}" aria-hidden="true"><Icon name={words.tone === "ok" ? "check" : words.tone ? "warning" : "info"} size={22} /></span>
      <div class="mid">
        <b class="big">{words.title}</b>
        <p>
          {#if won}<b class="won">{trf("wonAll", { size: size(won, lang), pct: pctText(percentSaved(last.before, last.after), lang) })}</b>{/if}
          {[won ? `${size(last.before, lang)} → ${size(last.after, lang)}` : "", last.skipped ? trf("skippedNow", { n: last.skipped }) : "", last.failed ? trf("failedNow", { n: last.failed }) : "", trf("tookTime", { t: duration(last.took, lang) })].filter(Boolean).join(" · ")}
        </p>
      </div>
      {#if last.failed && !store.totals.waiting}<button class="btn" onclick={() => store.cmd("again", { ids: store.items.filter((i) => i.status === "failed").map((i) => i.id) })}><Icon name="refresh" size={15} />{tr("again")}</button>{/if}
      {#if made.length}<button class="btn" {@attach tip(() => tr("copyResultsTip"))} onclick={() => store.copyResults(made.map((i) => i.id))}><Icon name="copy" size={15} />{tr("copy")}</button>{/if}
      <button class="btn" onclick={() => store.cmd("clear", { finished: true })}><Icon name="check" size={15} />{tr("clearDone")}</button>
      {#if t.waiting}
        <button class="btn primary big" onclick={() => store.start()}><Icon name="play" size={16} />{tr("start")}</button>
      {:else}
        <button class="btn primary big" onclick={() => (last.folder ? store.cmd("open_folder", { path: last.folder }) : store.cmd("open_output"))}><Icon name="folder" size={16} />{tr("openResults")}</button>
      {/if}
    {:else}
      <div class="mid">
        <div class="nums">
          <b class="big">{trf("nFiles", { n: (t.waiting || t.files).toLocaleString(lang === "tr" ? "tr-TR" : "en-GB") })}</b>
          <span class="was">{size(t.waiting ? t.waitingBytes : t.bytes, lang)}</span>
          {#if t.waiting && t.guess !== null}
            <Icon name="arrow" size={14} />
            <b class="will">≈ {size(t.guess, lang)}</b>
            {#if saved}<span class="badge ok">{trf("smaller", { pct: pctText(saved, lang) })}</span>{/if}
          {/if}
          {#if t.guessing}<span class="spin" {@attach tip(() => tr("guessing"))}></span>{/if}
        </div>
        <span class="bar-track whole" aria-hidden="true"><span class="bar-fill" style:width="{t.waiting && t.guess !== null ? Math.max(1.5, Math.min(100, (t.guess / Math.max(1, t.waitingBytes)) * 100)) : 0}%"></span></span>
      </div>
      {@render after()}
      <button class="btn primary big go" disabled={!t.waiting} onclick={() => store.start()}><Icon name="play" size={16} />{tr("start")}</button>
    {/if}
  </footer>
{/if}

{#snippet after()}
  <label class="after">
    <span>{tr("after")}</span>
    <Select small value={store.app?.after ?? "nothing"} choices={AFTER.map((a) => ({ value: a, label: tr(AFTER_KEY[a]) }))} label={tr("after")} onchange={(v) => store.setAfter(v)} />
  </label>
{/snippet}

<style>
  .bar {
    flex: none;
    flex-direction: row;
    align-items: center;
    gap: 14px;
    padding: 12px 14px 12px 20px;
    min-height: 74px;
  }
  .mid {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .big:not(.btn) {
    font-size: 14.5px;
    font-weight: 650;
  }
  .nums {
    display: flex;
    align-items: center;
    gap: 9px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .nums .was {
    color: var(--muted);
    font-size: 13.5px;
  }
  .nums :global(svg) {
    color: var(--muted);
  }
  .will {
    font-size: 16px;
    font-weight: 700;
    color: var(--accent-text);
  }
  p {
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .won {
    color: var(--ok-text);
    margin-right: 6px;
  }
  .bar-track {
    display: block;
  }
  .bar-track .bar-fill {
    display: block;
  }
  .still .bar-fill {
    opacity: 0.55;
  }
  .after {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--muted);
    flex: none;
  }
  .after :global(.select) {
    color: var(--text);
  }
  .go {
    min-width: 128px;
    justify-content: center;
  }
  .btn {
    flex: none;
  }
  .ring {
    flex: none;
    width: 50px;
    height: 50px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background:
      radial-gradient(closest-side, var(--ring-bg) 77%, transparent 79%),
      conic-gradient(var(--accent) var(--p), color-mix(in srgb, var(--text) 13%, transparent) 0);
    margin-left: -6px;
  }
  .bar {
    --ring-bg: var(--bg);
  }
  :global(:root[data-style="glass"]) .bar {
    --ring-bg: #f4f4f4;
  }
  :global(:root[data-style="glass"][data-theme="dark"]) .bar {
    --ring-bg: #2d2d2d;
  }
  .ring b {
    font-size: 12px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .mark {
    flex: none;
    width: 46px;
    height: 46px;
    margin-left: -6px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    box-shadow: var(--inset-sm);
    color: var(--muted);
  }
  .mark.tone-ok {
    color: var(--ok-text);
  }
  .mark.tone-warn {
    color: var(--warn-text);
  }
  .mark.tone-bad {
    color: var(--bad-text);
  }
</style>
