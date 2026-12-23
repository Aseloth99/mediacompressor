<script lang="ts">
  /** The dialogs over the window: trimming, naming a preset, and what is asked before something that matters. */
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Trim from "./Trim.svelte";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";
  import { photosOf } from "./queue";

  const p = $derived(store.panel);
  const close = () => (store.panel = null);
  const film = $derived(p?.kind === "trim" ? (store.items.find((i) => i.id === p.id) ?? null) : null);

  let text = $state("");
  $effect(() => {
    if (p) text = "";
  });
  async function savePreset() {
    const name = text.trim();
    if (!name) return;
    close();
    if ((await store.cmd("save_preset", { name })) !== undefined) store.say("success", "presetSaved", { arg: name, ms: 2500 });
    await store.refresh();
  }
  const px = $derived(Number(text));
  const pxOk = $derived(/^\d+$/.test(text) && px >= 16 && px <= 20_000);
  function savePixels() {
    if (p?.kind !== "pixels" || !pxOk) return;
    const { photos, films } = photosOf(store.items, p.ids);
    close();
    if (photos.length) void store.except(photos, { imageEdge: px });
    if (films.length) void store.except(films, { videoEdge: px });
  }

  /** The computer goes off a minute after the last file. */
  let left = $state(60);
  $effect(() => {
    if (p?.kind !== "shutdown") return;
    left = 60;
    const t = setInterval(() => (left = Math.max(0, left - 1)), 1000);
    return () => clearInterval(t);
  });
  let bin = $state(true);
  $effect(() => {
    if (p?.kind === "replace") void store.cmd<boolean>("can_replace").then((ok) => (bin = ok !== false));
  });
</script>

{#if film}
  {#key film.id}<Trim item={film} />{/key}
{:else if p?.kind === "preset"}
  <Dialog title={tr("presetSave")} icon="star" onClose={close}>
    <p class="hint">{tr("presetSaveHint")}</p>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field" bind:value={text} autofocus maxlength="40" spellcheck="false" placeholder={tr("presetExample")} aria-label={tr("presetName")} onkeydown={(e) => e.key === "Enter" && savePreset()} />
    {#snippet actions()}
      <button class="btn" onclick={close}>{tr("cancel")}</button>
      <button class="btn primary" disabled={!text.trim()} onclick={savePreset}>{tr("save")}</button>
    {/snippet}
  </Dialog>
{:else if p?.kind === "pixels"}
  <Dialog title={tr("resolution")} icon="resize" onClose={close}>
    <p class="hint">{tr("pixelsHint")}</p>
    <!-- svelte-ignore a11y_autofocus -->
    <input class={["field", { bad: !!text && !pxOk }]} bind:value={text} autofocus inputmode="numeric" maxlength="5" placeholder="1500" aria-label={tr("longestSide")} onkeydown={(e) => e.key === "Enter" && savePixels()} />
    {#snippet actions()}
      <button class="btn" onclick={close}>{tr("cancel")}</button>
      <button class="btn primary" disabled={!pxOk} onclick={savePixels}>{tr("apply")}</button>
    {/snippet}
  </Dialog>
{:else if p?.kind === "ffmpeg"}
  {const others = $derived(store.items.some((i) => i.kind === "image" && i.status === "waiting" && (!p.only || p.only.includes(i.id))))}
  <Dialog title={tr("ffmpegTitle")} icon="download" onClose={close}>
    <p>{tr("ffmpegText")}</p>
    <p class="hint">{tr("ffmpegHint")}</p>
    {#snippet actions()}
      {#if others}<button class="btn" onclick={() => (close(), store.start(p.only, true))}>{tr("onlyPhotos")}</button>{/if}
      <button
        class="btn primary"
        onclick={() => {
          close();
          void store.cmd("ffmpeg_download", { thenStart: !p.only });
        }}><Icon name="download" size={15} />{tr("ffmpegGet")}</button
      >
    {/snippet}
  </Dialog>
{:else if p?.kind === "replace"}
  <Dialog title={tr("replaceTitle")} icon="swap" onClose={close}>
    <p>{tr("replaceText")}</p>
    <p class={["hint", { "tone-bad": !bin }]}>{tr(bin ? "replaceHint" : "replaceNoBin")}</p>
    {#snippet actions()}
      <button class="btn" onclick={() => (close(), store.set({ output_mode: "folder" }))}>{tr("replaceNo")}</button>
      <button class="btn primary" onclick={() => store.agreeToReplace(p.only)}>{tr("replaceYes")}</button>
    {/snippet}
  </Dialog>
{:else if p?.kind === "stop"}
  <Dialog title={tr("stopTitle")} icon="stop" onClose={close}>
    <p>{tr("stopText")}</p>
    {#snippet actions()}
      <button class="btn" onclick={close}>{tr("stopNo")}</button>
      <button class="btn danger" onclick={() => (close(), store.cmd("stop"))}>{tr("stopYes")}</button>
    {/snippet}
  </Dialog>
{:else if p?.kind === "shutdown"}
  <Dialog title={tr("shutdownTitle")} icon="power">
    <p>{trf("shutdownText", { s: left })}</p>
    {#snippet actions()}
      <button class="btn primary big" onclick={() => (close(), store.cmd("cancel_shutdown"))}>{tr("shutdownNo")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .hint {
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }
  .hint.tone-bad {
    color: var(--bad-text);
  }
</style>
