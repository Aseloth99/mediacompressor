<script lang="ts">
  /** The column beside the list: ready-made settings, the quality, and what each kind of file becomes. */
  import Icon from "./Icon.svelte";
  import Group from "./Group.svelte";
  import Select from "./Select.svelte";
  import Slider from "./Slider.svelte";
  import Switch from "./Switch.svelte";
  import EdgePicker from "./EdgePicker.svelte";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import type { Key } from "./i18n";
  import type { AudioFormat, Codec, ImageFormat, Level, Metadata, OutputMode } from "./api";
  import { BUILT_IN, LIMITS, PRESET_ICON, edgeOf, fpsChoices, limitName, parseLimit, rateChoices, resOf, sums } from "./choices";
  import { shortPath } from "./format";
  import { codecName, formatName } from "./queue";

  const app = $derived(store.app!);
  const s = $derived(store.settings!);
  const sum = $derived(sums(s, store.lang, app.output));
  const smart = $derived(s.quality_mode === "smart");

  const LEVELS: { id: Level; key: Key; hint: Key }[] = [
    { id: "small", key: "levelSmall", hint: "levelSmallHint" },
    { id: "balanced", key: "levelBalanced", hint: "levelBalancedHint" },
    { id: "max", key: "levelMax", hint: "levelMaxHint" },
  ];
  const CODECS: Codec[] = ["h264", "hevc", "av1"];
  const CODEC_HINT: Record<Codec, Key> = { h264: "codecH264Hint", hevc: "codecHevcHint", av1: "codecAv1Hint" };
  const FORMATS: ImageFormat[] = ["original", "jpeg", "webp", "avif", "jxl", "png"];
  const FORMAT_HINT: Record<ImageFormat, Key> = { original: "fmtOriginalHint", jpeg: "fmtJpegHint", webp: "fmtWebpHint", avif: "fmtAvifHint", jxl: "fmtJxlHint", png: "fmtPngHint" };
  const SOUNDS: AudioFormat[] = ["original", "aac", "mp3", "opus"];
  const META: { id: Metadata; key: Key }[] = [
    { id: "keep", key: "metaKeep" },
    { id: "strip_gps", key: "metaGps" },
    { id: "strip_all", key: "metaAll" },
  ];
  const OUTS: { id: OutputMode; key: Key; hint: Key; icon: string }[] = [
    { id: "folder", key: "outFolder", hint: "outFolderHint", icon: "folder" },
    { id: "beside", key: "outBeside", hint: "outBesideHint", icon: "copy" },
    { id: "replace", key: "outReplace", hint: "outReplaceHint", icon: "swap" },
  ];

  /** The size limit of the user's own, while it is written. */
  let limit = $state<string | null>(null);
  const isOwn = $derived(s.target_size !== "off" && !LIMITS[s.target_size]);
  function saveLimit() {
    const v = limit === null ? null : parseLimit(limit);
    if (v) void store.set({ target_size: v });
    limit = null;
  }
  const limits = $derived([
    { value: "off", label: tr("limitOff") },
    { value: "discord", label: "Discord", hint: LIMITS.discord },
    { value: "email", label: tr("pr_email"), hint: LIMITS.email },
    { value: "whatsapp", label: "WhatsApp", hint: LIMITS.whatsapp },
    ...(isOwn ? [{ value: s.target_size, label: limitName(s.target_size, store.lang) }] : []),
    { value: "own", label: tr("customSize") },
  ]);
</script>

<aside class="card panel" aria-label={tr("panelTitle")}>
  <div class="scroll">
    <div class="top">
      <h3 class="card-title"><Icon name="sliders" size={15} />{tr("presets")}</h3>
      <button class="icon-btn mini" {@attach tip(() => tr("presetSaveTip"))} aria-label={tr("presetSave")} onclick={() => (store.panel = { kind: "preset" })}><Icon name="plus" size={14} /></button>
      <button class="icon-btn mini" {@attach tip(() => tr("panelHide"))} aria-label={tr("panelHide")} onclick={() => store.set({ left_panel_collapsed: true })}><Icon name="next" size={14} /></button>
    </div>
    <div class="presets" role="radiogroup" aria-label={tr("presets")}>
      {#each BUILT_IN as id (id)}
        <button class={["preset", { on: app.profile === id }]} role="radio" aria-checked={app.profile === id} {@attach tip(() => tr(`pr_${id}Hint` as Key))} onclick={() => store.preset(id)}>
          <Icon name={PRESET_ICON[id]} size={17} />
          <span>{tr(`pr_${id}` as Key)}</span>
        </button>
      {/each}
    </div>
    {#if app.presets.length}
      <div class="own">
        {#each app.presets as p (p.id)}
          <span class={["chip", { on: app.profile === p.id }]}>
            <button role="radio" aria-checked={app.profile === p.id} onclick={() => store.preset(p.id)}><Icon name="star" size={13} />{p.name}</button>
            <button class="del" {@attach tip(() => tr("presetDelete"))} aria-label="{tr('presetDelete')}: {p.name}" onclick={() => store.cmd("delete_preset", { id: p.id })}><Icon name="x" size={11} /></button>
          </span>
        {/each}
      </div>
    {/if}
    {#if app.profile === "custom"}
      <p class="note"><Icon name="edit" size={13} />{tr("presetCustom")} <button class="link" onclick={() => (store.panel = { kind: "preset" })}>{tr("presetSave")}</button></p>
    {/if}

    <div class="quality">
      <div class="top">
        <h3 class="card-title"><Icon name="gauge" size={15} />{tr("quality")}</h3>
        <div class="seg small" role="radiogroup" aria-label={tr("quality")}>
          <button role="radio" aria-checked={smart} class={{ on: smart }} {@attach tip(() => tr("smartTip"))} onclick={() => store.set({ quality_mode: "smart" })}>{tr("smart")}</button>
          <button role="radio" aria-checked={!smart} class={{ on: !smart }} onclick={() => store.set({ quality_mode: "manual" })}>{tr("manual")}</button>
        </div>
      </div>
      {#if smart}
        <div class="levels" role="radiogroup" aria-label={tr("quality")}>
          {#each LEVELS as l, i (l.id)}
            <button role="radio" aria-checked={s.quality_level === l.id} class={{ on: s.quality_level === l.id }} onclick={() => store.set({ quality_level: l.id })}>
              <span class="bars" aria-hidden="true">{#each [0, 1, 2] as n (n)}<i class={{ full: n <= i }}></i>{/each}</span>
              {tr(l.key)}
            </button>
          {/each}
        </div>
        <p class="hint">{tr(LEVELS.find((l) => l.id === s.quality_level)!.hint)}</p>
      {:else}
        <div class="f">
          <span class="lbl">{tr("filmQuality")}</span>
          <Slider value={s.crf} min={14} max={38} label={tr("filmQuality")} text={(v) => `CRF ${v}`} ends={[tr("endBest"), tr("endSmall")]} disabled={s.bitrate !== "auto"} onchange={(v) => store.set({ crf: v })} />
        </div>
        <div class="f">
          <span class="lbl">{tr("bitrate")}</span>
          <Select value={s.bitrate} choices={rateChoices(s.bitrate, true, store.lang)} label={tr("bitrate")} onchange={(v) => store.set({ bitrate: v })} />
        </div>
        <Switch checked={s.image_quality_auto} label={tr("photoAuto")} onchange={(v) => store.set({ image_quality_auto: v })} />
        {#if !s.image_quality_auto}
          <Slider value={s.image_quality} min={20} max={100} label={tr("photoQuality")} ends={[tr("endSmall"), tr("endBest")]} onchange={(v) => store.set({ image_quality: v })} />
        {/if}
      {/if}
    </div>

    <Group id="film" icon="video" title={tr("groupFilm")} sum={sum.film}>
      <div class="f">
        <span class="lbl">{tr("codec")}</span>
        <div class="seg even">
          {#each CODECS as c (c)}<button class={{ on: s.codec === c }} onclick={() => store.set({ codec: c })}>{codecName(c)}</button>{/each}
        </div>
        <p class="hint">{tr(CODEC_HINT[s.codec])}</p>
      </div>
      <div class="two">
        <div class="f">
          <span class="lbl">{tr("resolution")}</span>
          <EdgePicker edge={edgeOf(s.video_res)} film label={tr("resolution")} onchange={(e) => store.set({ video_res: resOf(e, true) })} />
        </div>
        <div class="f">
          <span class="lbl">{tr("fps")}</span>
          <Select value={s.fps} choices={fpsChoices(s.fps, store.lang)} label={tr("fps")} onchange={(v) => store.set({ fps: v })} />
        </div>
      </div>
      <div class="f">
        <span class="lbl">{tr("gifs")}</span>
        <div class="seg even">
          {#each ["video", "webp", "gif"] as const as g (g)}<button class={{ on: s.gif_output === g }} onclick={() => store.set({ gif_output: g })}>{g === "video" ? "MP4" : formatName(g)}</button>{/each}
        </div>
      </div>
      <Switch checked={s.remove_audio} label={tr("removeAudio")} onchange={(v) => store.set({ remove_audio: v })} />
    </Group>

    <Group id="photo" icon="image" title={tr("groupPhoto")} sum={sum.photo}>
      <div class="f">
        <span class="lbl">{tr("format")}</span>
        <Select value={s.image_format} choices={FORMATS.map((f) => ({ value: f, label: f === "original" ? tr("sameFormat") : formatName(f), hint: tr(FORMAT_HINT[f]) }))} label={tr("format")} onchange={(v) => store.set({ image_format: v })} />
      </div>
      <div class="f">
        <span class="lbl">{tr("longestSide")}</span>
        <EdgePicker edge={edgeOf(s.image_res)} film={false} label={tr("longestSide")} onchange={(e) => store.set({ image_res: resOf(e, false) })} />
      </div>
      <div class="f">
        <span class="lbl">{tr("metadata")}</span>
        <Select value={s.metadata} choices={META.map((m) => ({ value: m.id, label: tr(m.key) }))} label={tr("metadata")} onchange={(v) => store.set({ metadata: v })} />
        <p class="hint">{tr("metadataHint")}</p>
      </div>
    </Group>

    <Group id="sound" icon="music" title={tr("groupSound")} sum={sum.sound}>
      <div class="two">
        <div class="f">
          <span class="lbl">{tr("soundFormat")}</span>
          <Select value={s.audio_format} choices={SOUNDS.map((f) => ({ value: f, label: f === "original" ? tr("sameFormat") : codecName(f) }))} label={tr("soundFormat")} onchange={(v) => store.set({ audio_format: v })} />
        </div>
        <div class="f">
          <span class="lbl">{tr("soundRate")}</span>
          <Select value={s.audio_bitrate} choices={rateChoices(s.audio_bitrate, false, store.lang)} label={tr("soundRate")} onchange={(v) => store.set({ audio_bitrate: v })} />
        </div>
      </div>
      <p class="hint">{tr("soundHint")}</p>
    </Group>

    <Group id="limit" icon="target" title={tr("groupLimit")} sum={sum.limit}>
      {#if limit === null}
        <Select value={s.target_size} choices={limits} label={tr("groupLimit")} onchange={(v) => (v === "own" ? (limit = isOwn ? limitName(s.target_size, store.lang) : "") : store.set({ target_size: v }))} />
      {:else}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class={["field", { bad: !!limit && !parseLimit(limit) }]}
          bind:value={limit}
          autofocus
          placeholder={tr("limitExample")}
          aria-label={tr("groupLimit")}
          onblur={saveLimit}
          onkeydown={(e) => {
            if (e.key === "Enter") saveLimit();
            if (e.key === "Escape") {
              e.stopPropagation();
              limit = null;
            }
          }}
        />
      {/if}
      <p class="hint">{tr("limitHint")}</p>
    </Group>

    <Group id="output" icon="save" title={tr("groupOutput")} sum={sum.output}>
      <div class="outs" role="radiogroup" aria-label={tr("groupOutput")}>
        {#each OUTS as o (o.id)}
          <button role="radio" aria-checked={s.output_mode === o.id} class={{ on: s.output_mode === o.id }} onclick={() => store.set({ output_mode: o.id })}>
            <i class="dot" aria-hidden="true"></i>
            <span><b>{tr(o.key)}</b><small>{o.id === "beside" ? trf("outBesideHint", { name: `foto${app.suffix}.jpg` }) : tr(o.hint)}</small></span>
          </button>
        {/each}
      </div>
      {#if s.output_mode === "folder"}
        <div class="folder">
          <button class="path" {@attach tip(() => app.output)} onclick={() => store.cmd("open_output")}><Icon name="folder" size={14} /><span>{shortPath(app.output, 30)}</span></button>
          <button class="btn sm" onclick={() => store.cmd("pick_folder", { purpose: "output" })}>{tr("change")}</button>
          {#if s.last_output}<button class="icon-btn mini" {@attach tip(() => tr("outputDefault"))} aria-label={tr("outputDefault")} onclick={() => store.set({ last_output: "" })}><Icon name="undo" size={13} /></button>{/if}
        </div>
      {/if}
    </Group>
  </div>
</aside>

<style>
  .panel {
    flex: none;
    width: 332px;
    min-height: 0;
    padding: 0;
    overflow: hidden;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 16px 4px;
    display: flex;
    flex-direction: column;
    scrollbar-gutter: stable;
    padding-right: 8px;
  }
  .scroll::-webkit-scrollbar-track {
    margin: 14px 0;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  .top h3 {
    flex: 1;
    margin: 0;
  }
  .mini {
    width: 28px;
    height: 28px;
    border-radius: 9px;
  }
  .presets {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 9px;
  }
  .preset {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 56px;
    border-radius: 13px;
    box-shadow: var(--raised-sm);
    font-size: 11.5px;
    font-weight: 600;
    transition:
      box-shadow 0.15s,
      color 0.15s;
  }
  .preset :global(svg) {
    color: var(--muted);
    transition: color 0.15s;
  }
  .preset:hover :global(svg) {
    color: var(--accent-text);
  }
  .preset.on {
    color: var(--accent-text);
    box-shadow:
      var(--inset-sm),
      inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 60%, transparent);
  }
  .preset.on :global(svg) {
    color: var(--accent-text);
  }
  .own {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 11px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    height: 28px;
    border-radius: 14px;
    box-shadow: var(--raised-sm);
    max-width: 100%;
  }
  .chip.on {
    color: var(--accent-text);
    box-shadow:
      var(--inset-sm),
      inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 60%, transparent);
  }
  .chip button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    padding: 0 3px 0 11px;
    border-radius: 14px;
    background: transparent;
    font-size: 12px;
    font-weight: 600;
    min-width: 0;
    white-space: nowrap;
  }
  .chip .del {
    padding: 0 9px 0 5px;
    color: var(--muted);
  }
  .chip .del:hover {
    color: var(--bad-text);
  }
  .note {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 11px;
    font-size: 12px;
    color: var(--muted);
  }
  .link {
    background: transparent;
    color: var(--accent-text);
    font-weight: 650;
    text-decoration: underline;
    text-underline-offset: 2px;
    padding: 0;
  }
  .quality {
    display: flex;
    flex-direction: column;
    gap: 9px;
    margin: 15px 0 11px;
  }
  .quality .top {
    margin-bottom: 0;
  }
  .seg.small button {
    padding: 4px 11px;
    font-size: 12px;
  }
  .levels {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 4px;
    padding: 4px;
    border-radius: 14px;
    box-shadow: var(--inset-sm);
  }
  .levels button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    padding: 8px 4px 7px;
    border-radius: 11px;
    background: transparent;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
    transition: box-shadow 0.15s;
  }
  .levels button.on {
    color: var(--text);
    background: var(--bg);
    box-shadow: var(--raised-sm);
  }
  .bars {
    display: flex;
    align-items: flex-end;
    gap: 3px;
    height: 14px;
  }
  .bars i {
    width: 5px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--text) 18%, transparent);
  }
  .bars i:nth-child(1) {
    height: 6px;
  }
  .bars i:nth-child(2) {
    height: 10px;
  }
  .bars i:nth-child(3) {
    height: 14px;
  }
  .bars i.full {
    background: color-mix(in srgb, var(--text) 48%, transparent);
  }
  .levels .on .bars i.full {
    background: var(--accent);
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .lbl {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .hint {
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--muted);
  }
  .seg.even {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
  }
  .outs {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin: 0 -4px;
  }
  .outs button {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 7px 8px;
    border-radius: 11px;
    background: transparent;
    text-align: left;
  }
  .outs button:hover {
    background: color-mix(in srgb, var(--text) 5%, transparent);
  }
  .outs span {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .outs b {
    font-size: 12.5px;
    font-weight: 600;
  }
  .outs small {
    font-size: 11.5px;
    color: var(--muted);
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .dot {
    flex: none;
    width: 16px;
    height: 16px;
    margin-top: 1px;
    border-radius: 50%;
    box-shadow: var(--inset-sm);
    display: grid;
    place-items: center;
  }
  .on .dot::after {
    content: "";
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .path {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 10px;
    border-radius: 10px;
    background: transparent;
    box-shadow: var(--inset-sm);
    font-size: 11.5px;
  }
  .path :global(svg) {
    flex: none;
    color: var(--accent-text);
  }
  .path span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
