<script lang="ts">
  /** The strips under the title bar: the missing video engine, and the publisher's notice (× dismisses it for good). */
  import Icon from "./Icon.svelte";
  import { store } from "./store.svelte";
  import { tr, trf, tx } from "./tr";
  import { percent, pctText } from "./format";

  const ff = $derived(store.app?.ffmpeg ?? { state: "found" as const });
  /** Only when something in the list needs it. */
  const wanted = $derived(store.items.some((i) => i.kind !== "image" && i.status === "waiting"));
  const notice = $derived(store.app?.notice ?? null);
</script>

{#if ff.state === "loading"}
  <div class="banner info" role="status">
    <Icon name="download" size={16} />
    <p>{trf("ffLoadingStrip", { pct: pctText(percent(ff.done ?? 0), store.lang) })}<span class="track"><i style:width="{(ff.done ?? 0) * 100}%"></i></span></p>
    <button class="btn sm" onclick={() => store.cmd("ffmpeg_cancel")}>{tr("cancel")}</button>
  </div>
{:else if wanted && (ff.state === "missing" || ff.state === "failed")}
  <div class={["banner", { bad: ff.state === "failed" }]} role="status">
    <Icon name="warning" size={16} />
    <p>{ff.state === "failed" && ff.error ? tx(ff.error) : tr("ffMissingStrip")}</p>
    <button class="btn sm" onclick={() => store.cmd("ffmpeg_download", { thenStart: false })}><Icon name="download" size={14} />{tr(ff.state === "failed" ? "again" : "ffGet")}</button>
  </div>
{/if}
{#if notice}
  <div class={["banner", { info: notice.level !== "warn" }]} role="status">
    <Icon name={notice.level === "warn" ? "warning" : "info"} size={16} />
    <p>{notice.text}</p>
    {#if notice.url}
      <button class="btn sm" onclick={() => store.cmd("open_link", { url: notice.url })}><Icon name="external" size={14} />{tr("open")}</button>
    {/if}
    <button class="x" aria-label={tr("close")} onclick={() => store.set({ dismissed_notice: notice.id })}><Icon name="x" size={14} /></button>
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px 8px 14px;
    margin: 0 20px 10px;
    border-radius: 14px;
    color: var(--warn-text);
    background: color-mix(in srgb, var(--warn) 12%, var(--bg));
    box-shadow: var(--inset-sm);
    flex: none;
  }
  .banner.bad {
    color: var(--bad-text);
    background: color-mix(in srgb, var(--bad) 10%, var(--bg));
  }
  .banner.info {
    color: var(--accent-text);
    background: color-mix(in srgb, var(--accent) 10%, var(--bg));
  }
  .banner :global(svg) {
    flex: none;
  }
  p {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text);
  }
  .track {
    display: block;
    height: 4px;
    margin-top: 5px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--text) 12%, transparent);
  }
  .track i {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--accent);
    transition: width 0.3s linear;
  }
  .x {
    width: 26px;
    height: 26px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    flex: none;
    color: var(--muted);
    background: transparent;
  }
  .x:hover {
    color: var(--text);
    background: color-mix(in srgb, var(--text) 8%, transparent);
  }
</style>
