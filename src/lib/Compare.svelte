<script lang="ts">
  /**
   * Before and after, side by side under a line that can be dragged. A photo is really written with the chosen
   * settings (and every other format is tried, to compare the sizes); a film shows a few seconds of itself. What is
   * tried here changes nothing until it is taken over.
   */
  import { onMount, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Slider from "./Slider.svelte";
  import type { FilmSides, ImageFormat, ImageSides, Level, Settings } from "./api";
  import { store } from "./store.svelte";
  import { call, errorKey } from "./backend";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";
  import type { Key } from "./i18n";
  import { clock, percentSaved, pctText, pixels, size } from "./format";
  import { codecName, formatName, howText, scoreKey, troubleText } from "./queue";

  const lang = $derived(store.lang);
  const item = $derived(store.items.find((i) => i.id === store.compared) ?? null);
  const film = $derived(item?.kind === "video");
  const all = $derived(store.shown.filter((i) => i.kind !== "audio" && !i.facts?.offline));
  const at = $derived(all.findIndex((i) => i.id === store.compared));

  // ---------------------------------------------------------------- what is tried

  const s = store.settings!;
  const o = untrack(() => item?.overrides);
  let level = $state<Level | null>(o?.level ?? (s.quality_mode === "smart" ? s.quality_level : null));
  let q = $state(s.image_quality);
  let crf = $state(s.crf);
  let format = $state<ImageFormat>(o?.imageFormat ?? s.image_format);
  let codec = $state(s.codec);
  /** The second of the film the piece begins at; null = where there is something to see. */
  let from = $state<number | null>(null);

  const change = $derived.by((): Partial<Settings> => {
    const quality: Partial<Settings> = level ? { quality_mode: "smart", quality_level: level } : film ? { quality_mode: "manual", crf, bitrate: "auto" } : { quality_mode: "manual", image_quality: q, image_quality_auto: false };
    return film ? { ...quality, codec } : { ...quality, image_format: format };
  });

  let photo = $state.raw<ImageSides | null>(null);
  let piece = $state.raw<FilmSides | null>(null);
  let trouble = $state("");
  let busy = $state(true);
  let turn = 0;
  const sides = $derived(film ? piece : photo);

  /** The other formats of a photo: how big each would be with this quality. */
  const FORMATS: ImageFormat[] = ["jpeg", "webp", "avif", "jxl"];
  let tried = $state.raw<Partial<Record<ImageFormat, { bytes: number; score: number | null } | "none">>>({});

  async function look(id: number, c: Partial<Settings>, begin: number | null, isFilm: boolean) {
    const mine = ++turn;
    busy = true;
    trouble = "";
    try {
      if (isFilm) {
        const p = await call<FilmSides>("compare_film", { id, change: c, at: begin });
        if (mine !== turn) return;
        piece = p;
      } else {
        const p = await call<ImageSides>("compare_image", { id, change: c });
        if (mine !== turn) return;
        photo = p;
      }
    } catch (e) {
      if (mine !== turn) return;
      const key = errorKey(e);
      if (key !== "stopped") trouble = troubleText(lang, key);
    }
    busy = false;
    if (isFilm || trouble) return;
    // the one on the screen is known to the byte; the others are reckoned
    const now = photo && FORMATS.find((f) => f === (photo!.ext === "jpg" ? "jpeg" : photo!.ext));
    tried = now ? { [now]: { bytes: photo!.afterBytes, score: photo!.score } } : {};
    for (const f of FORMATS) {
      if (f === now) continue;
      try {
        const r = await call<{ bytes: number; score: number | null }>("compare_size", { id, change: { ...c, image_format: f } });
        if (mine !== turn) return;
        tried = { ...tried, [f]: r };
      } catch {
        if (mine !== turn) return;
        tried = { ...tried, [f]: "none" };
      }
    }
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const [id, c, begin, isFilm] = [item?.id, change, from, film];
    if (id === undefined) return;
    clearTimeout(timer);
    timer = setTimeout(() => void look(id, c, begin, isFilm), untrack(() => (sides ? 160 : 0)));
    return () => clearTimeout(timer);
  });
  onMount(() => () => {
    turn++;
    void call("compare_end").catch(() => {});
  });
  function go(d: number) {
    const next = all[at + d];
    if (!next) return;
    turn++;
    [photo, piece, trouble, tried, from] = [null, null, "", {}, null];
    level = next.overrides?.level ?? level;
    format = next.overrides?.imageFormat ?? s.image_format;
    fit();
    store.compared = next.id;
    store.choose(next.id);
  }
  $effect(() => {
    if (!item) store.view = "main";
  });

  // ---------------------------------------------------------------- the picture

  let stage = $state<HTMLElement>();
  let box = $state({ w: 800, h: 500 });
  let full = $state({ w: 0, h: 0 });
  let line = $state(50);
  /** Magnification over "fits the window"; the shift is in stage pixels. */
  let zoom = $state(1);
  let shift = $state({ x: 0, y: 0 });
  const base = $derived(full.w && full.h ? Math.min(box.w / full.w, box.h / full.h) : 1);
  const scale = $derived(base * zoom);
  const real = $derived(Math.round(scale * (window.devicePixelRatio || 1) * 100));
  const drawn = $derived({ w: full.w * scale, h: full.h * scale });
  const pos = $derived({ x: (box.w - drawn.w) / 2 + shift.x, y: (box.h - drawn.h) / 2 + shift.y });

  function fit() {
    zoom = 1;
    shift = { x: 0, y: 0 };
  }
  function keep(x: number, y: number, z: number) {
    const [w, h] = [full.w * base * z, full.h * base * z];
    const [mx, my] = [Math.max(0, (w - box.w) / 2), Math.max(0, (h - box.h) / 2)];
    shift = { x: Math.max(-mx, Math.min(mx, x)), y: Math.max(-my, Math.min(my, y)) };
  }
  /** Zooms so that the point under the pointer stays where it is. */
  function zoomTo(z: number, px = box.w / 2, py = box.h / 2) {
    const n = Math.max(1, Math.min(Math.max(8, 4 / base), z));
    const [dx, dy] = [px - box.w / 2 - shift.x, py - box.h / 2 - shift.y];
    const k = n / zoom;
    zoom = n;
    keep(shift.x - dx * (k - 1), shift.y - dy * (k - 1), n);
  }
  function wheel(e: WheelEvent) {
    e.preventDefault();
    const r = stage!.getBoundingClientRect();
    zoomTo(zoom * Math.exp(-e.deltaY / 420), e.clientX - r.left, e.clientY - r.top);
  }
  let held: { x: number; y: number; sx: number; sy: number; line: boolean } | null = null;
  function down(e: PointerEvent) {
    if (e.button !== 0 || (e.target as Element).closest("button")) return;
    const r = stage!.getBoundingClientRect();
    const onLine = Math.abs(e.clientX - r.left - (box.w * line) / 100) < 26 || zoom <= 1.001;
    held = { x: e.clientX, y: e.clientY, sx: shift.x, sy: shift.y, line: onLine };
    stage!.setPointerCapture(e.pointerId);
    move(e);
  }
  function move(e: PointerEvent) {
    if (!held) return;
    const r = stage!.getBoundingClientRect();
    if (held.line) line = Math.max(0, Math.min(100, ((e.clientX - r.left) / box.w) * 100));
    else keep(held.sx + e.clientX - held.x, held.sy + e.clientY - held.y, zoom);
  }
  function loaded(e: Event) {
    const el = e.currentTarget as HTMLImageElement | HTMLVideoElement;
    const [w, h] = el instanceof HTMLVideoElement ? [el.videoWidth, el.videoHeight] : [el.naturalWidth, el.naturalHeight];
    if (w && h) full = { w, h };
  }

  // the two films run together: the second follows the first
  let va = $state<HTMLVideoElement>();
  let vb = $state<HTMLVideoElement>();
  let playing = $state(true);
  let time = $state(0);
  $effect(() => {
    if (!va || !vb || !piece) return;
    let frame = 0;
    const [a, b] = [va, vb];
    const tick = () => {
      time = a.currentTime;
      if (Math.abs(b.currentTime - a.currentTime) > 0.07 && !b.seeking) b.currentTime = a.currentTime;
      if (playing && a.paused && a.readyState > 2 && b.readyState > 2) void Promise.all([a.play(), b.play()]).catch(() => {});
      if (!playing && !a.paused) (a.pause(), b.pause());
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  });

  function key(e: KeyboardEvent) {
    if ((e.target as Element).closest?.("input") || store.panel || e.ctrlKey || e.altKey) return;
    const act: Record<string, () => void> = {
      Escape: () => (store.view = "main"),
      ArrowLeft: () => (line = Math.max(0, line - 4)),
      ArrowRight: () => (line = Math.min(100, line + 4)),
      PageUp: () => go(-1),
      PageDown: () => go(1),
      "+": () => zoomTo(zoom * 1.4),
      "-": () => zoomTo(zoom / 1.4),
      "0": fit,
      "1": () => zoomTo(1 / (window.devicePixelRatio || 1) / base),
      " ": () => (playing = !playing),
    };
    if (!act[e.key]) return;
    e.preventDefault();
    act[e.key]();
  }

  // ---------------------------------------------------------------- taking it over

  const LEVELS: { id: Level; key: Key }[] = [
    { id: "small", key: "levelSmall" },
    { id: "balanced", key: "levelBalanced" },
    { id: "max", key: "levelMax" },
  ];
  async function forThis() {
    if (!item) return;
    const c: Parameters<typeof store.except>[1] = {};
    if (level) c.level = level;
    if (!film && format !== s.image_format) c.imageFormat = format;
    else if (!film && item.overrides?.imageFormat) c.imageFormat = "unset";
    await store.except([item.id], c);
    store.say("success", "takenForThis", { ms: 2200 });
    store.view = "main";
  }
  async function forAll() {
    if (await store.set(change)) store.say("success", "takenForAll", { ms: 2200 });
    store.view = "main";
  }
  const saved = $derived(sides ? percentSaved(sides.beforeBytes, sides.afterBytes) : 0);
  const smallest = $derived(Math.min(...FORMATS.map((f) => tried[f]).map((r) => (r && r !== "none" ? r.bytes : Infinity))));
</script>

<svelte:window onkeydown={key} />

{#if item}
  <div class="compare">
    <div class="left">
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class={["stage", { grab: zoom > 1.001, busy: busy && !sides }]} bind:this={stage} bind:clientWidth={box.w} bind:clientHeight={box.h} onwheel={wheel} onpointerdown={down} onpointermove={move} onpointerup={() => (held = null)} onlostpointercapture={() => (held = null)} ondblclick={() => (zoom > 1.001 ? fit() : zoomTo(1 / (window.devicePixelRatio || 1) / base))}>
        {#if sides}
          {#key sides.before}
            <div class="layer" style:clip-path="inset(0 {100 - line}% 0 0)">
              {#if film}
                <!-- svelte-ignore a11y_media_has_caption -->
                <video bind:this={va} src={sides.before} muted loop playsinline preload="auto" onloadedmetadata={loaded} style:width="{drawn.w}px" style:height="{drawn.h}px" style:translate="{pos.x}px {pos.y}px"></video>
              {:else}
                <img src={sides.before} alt={tr("before")} draggable="false" onload={loaded} style:width="{drawn.w}px" style:height="{drawn.h}px" style:translate="{pos.x}px {pos.y}px" class={{ sharp: real > 200 }} />
              {/if}
            </div>
          {/key}
          {#key sides.after}
            <div class="layer" style:clip-path="inset(0 0 0 {line}%)">
              {#if film}
                <!-- svelte-ignore a11y_media_has_caption -->
                <video bind:this={vb} src={sides.after} muted loop playsinline preload="auto" style:width="{drawn.w}px" style:height="{drawn.h}px" style:translate="{pos.x}px {pos.y}px"></video>
              {:else}
                <img src={sides.after} alt={tr("after2")} draggable="false" style:width="{drawn.w}px" style:height="{drawn.h}px" style:translate="{pos.x}px {pos.y}px" class={{ sharp: real > 200 }} />
              {/if}
            </div>
          {/key}
          <span class="cut" style:left="{line}%" aria-hidden="true"><i><Icon name="handle" size={18} /></i></span>
          <span class={["cap l", { dim: line < 14 }]}>{tr("before")} · {size(sides.beforeBytes, lang)}</span>
          <span class={["cap r", { dim: line > 86 }]}>{tr("after2")} · {film ? "≈ " : ""}{size(sides.afterBytes, lang)}</span>
        {/if}
        {#if busy}
          <span class="wait"><span class="spin"></span>{tr(film ? "makingPiece" : "makingPhoto")}</span>
        {/if}
        {#if trouble}<div class="empty"><span class="big"><Icon name="warning" size={26} /></span><b>{trouble}</b></div>{/if}
      </div>
      <div class="under">
        <button class="icon-btn" disabled={at <= 0} {@attach tip(() => tr("prevFile"))} aria-label={tr("prevFile")} onclick={() => go(-1)}><Icon name="back" size={15} /></button>
        <button class="icon-btn" disabled={at < 0 || at >= all.length - 1} {@attach tip(() => tr("nextFile"))} aria-label={tr("nextFile")} onclick={() => go(1)}><Icon name="next" size={15} /></button>
        {#if film && piece}
          <button class="icon-btn" {@attach tip(() => tr(playing ? "pause" : "play"))} aria-label={tr(playing ? "pause" : "play")} onclick={() => (playing = !playing)}><Icon name={playing ? "pause" : "play"} size={14} /></button>
          <span class="time">{clock(piece.start + time)}</span>
          <div class="where" {@attach tip(() => tr("whereTip"))}>
            <Slider value={piece.start} min={0} max={Math.max(1, Math.floor((item.facts?.seconds ?? 1) - piece.seconds))} label={tr("whereTip")} text={(v) => `${clock(v)} – ${clock(v + piece!.seconds)}`} onchange={(v) => (from = v)} />
          </div>
        {:else}
          <span class="grow"></span>
          <span class="hint">{tr("compareHint")}</span>
          <span class="grow"></span>
        {/if}
        <button class="icon-btn" disabled={zoom <= 1.001} aria-label={tr("zoomOut")} {@attach tip(() => tr("zoomOut"))} onclick={() => zoomTo(zoom / 1.5)}><Icon name="minus" size={15} /></button>
        <button class="real" {@attach tip(() => tr("zoomTip"))} onclick={() => (zoom > 1.001 ? fit() : zoomTo(1 / (window.devicePixelRatio || 1) / base))}>{pctText(real, lang)}</button>
        <button class="icon-btn" aria-label={tr("zoomIn")} {@attach tip(() => tr("zoomIn"))} onclick={() => zoomTo(zoom * 1.5)}><Icon name="plus" size={15} /></button>
      </div>
    </div>

    <aside class="card side">
      <div class="result">
        {#if sides}
          <p class="from">{size(sides.beforeBytes, lang)}</p>
          <p class="to">{film ? "≈ " : ""}{size(sides.afterBytes, lang)}</p>
          {#if photo?.kept}
            <span class="badge">{tr("noGainTip")}</span>
          {:else}
            <span class="badge ok">{trf("smaller", { pct: pctText(saved, lang) })}</span>
          {/if}
          {#if sides.score !== null}<p class="score"><Icon name="eye" size={14} />{tr(scoreKey(sides.score, film))}</p>{/if}
          <p class="more">
            {#if photo}{pixels(...photo.beforeSize)}{#if photo.afterSize[0] !== photo.beforeSize[0]}&nbsp;→ {pixels(...photo.afterSize)}{/if}{/if}
            {#if piece}{howText(`${codec} ${/nvenc|amf|qsv/.exec(piece.encoder)?.[0] ?? "cpu"}`, lang)}{/if}
          </p>
        {:else}
          <p class="from">{size(item.bytes, lang)}</p>
          <p class="to">…</p>
        {/if}
      </div>

      <div class="f">
        <b class="lbl">{tr("quality")}</b>
        <div class="seg even">
          {#each LEVELS as l (l.id)}<button class={{ on: level === l.id }} onclick={() => (level = l.id)}>{tr(l.key)}</button>{/each}
          <button class={{ on: level === null }} onclick={() => (level = null)}>{tr("manual")}</button>
        </div>
        {#if level === null}
          {#if film}
            <Slider value={crf} min={14} max={38} label={tr("filmQuality")} text={(v) => `CRF ${v}`} ends={[tr("endBest"), tr("endSmall")]} onchange={(v) => (crf = v)} />
          {:else}
            <Slider value={q} min={20} max={100} label={tr("photoQuality")} ends={[tr("endSmall"), tr("endBest")]} onchange={(v) => (q = v)} />
          {/if}
        {/if}
      </div>

      {#if film}
        <div class="f">
          <b class="lbl">{tr("codec")}</b>
          <div class="seg even">
            {#each ["h264", "hevc", "av1"] as const as c (c)}<button class={{ on: codec === c }} onclick={() => (codec = c)}>{codecName(c)}</button>{/each}
          </div>
        </div>
      {:else}
        <div class="f">
          <b class="lbl">{tr("format")}</b>
          <div class="formats" role="radiogroup" aria-label={tr("format")}>
            <button role="radio" aria-checked={format === "original"} class={{ on: format === "original" }} onclick={() => (format = "original")}><b>{tr("sameFormat")}</b></button>
            {#each FORMATS as f (f)}
              {const r = $derived(tried[f])}
              <button role="radio" aria-checked={format === f} class={{ on: format === f }} disabled={r === "none"} onclick={() => (format = f)}>
                <b>{formatName(f)}</b>
                {#if r && r !== "none"}
                  <span class="meter" aria-hidden="true"><i class={{ best: r.bytes === smallest }} style:width="{Math.max(3, Math.min(100, (r.bytes / item.bytes) * 100))}%"></i></span>
                  <span class="b">{size(r.bytes, lang)}</span>
                {:else if r === "none"}
                  <span class="b">—</span>
                {:else}
                  <span class="spin"></span>
                {/if}
              </button>
            {/each}
          </div>
        </div>
      {/if}

      <span class="grow"></span>
      <button class="btn primary big" onclick={forAll}><Icon name="check" size={16} />{tr("useForAll")}</button>
      <button class="btn" disabled={level === null || (film && codec !== s.codec)} {@attach tip(() => (level === null || (film && codec !== s.codec) ? tr("onlyForAllTip") : undefined))} onclick={forThis}>{tr("useForThis")}</button>
    </aside>
  </div>
{/if}

<style>
  .compare {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 18px;
    padding: 4px 18px 18px;
  }
  .left {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    border-radius: 18px;
    overflow: hidden;
    background: #1c1c1c;
    box-shadow: inset 0 0 0 1px rgba(128, 128, 128, 0.25);
    cursor: ew-resize;
    touch-action: none;
    outline: none;
  }
  .stage.grab {
    cursor: grab;
  }
  .stage.busy {
    cursor: progress;
  }
  .layer {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .layer img,
  .layer video {
    position: absolute;
    left: 0;
    top: 0;
    max-width: none;
    object-fit: fill;
    /* see-through pictures lie on a chess board */
    background: repeating-conic-gradient(#4b4b4b 0 25%, #3a3a3a 0 50%) 0 0 / 18px 18px;
  }
  .layer .sharp {
    image-rendering: pixelated;
  }
  .cut {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: #fff;
    box-shadow: 0 0 5px rgba(0, 0, 0, 0.7);
    pointer-events: none;
  }
  .cut i {
    position: absolute;
    top: 50%;
    left: 50%;
    translate: -50% -50%;
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    color: #222;
    background: #fff;
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.5);
  }
  .cap {
    position: absolute;
    top: 12px;
    padding: 4px 11px;
    border-radius: 12px;
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: #fff;
    background: rgba(0, 0, 0, 0.62);
    pointer-events: none;
    transition: opacity 0.2s;
  }
  .cap.l {
    left: 12px;
  }
  .cap.r {
    right: 12px;
  }
  .cap.dim {
    opacity: 0;
  }
  .wait {
    position: absolute;
    left: 50%;
    bottom: 18px;
    translate: -50% 0;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 15px;
    border-radius: 16px;
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    color: #fff;
    background: rgba(0, 0, 0, 0.68);
  }
  .stage .empty {
    position: absolute;
    inset: 0;
    background: var(--bg);
  }
  .under {
    display: flex;
    align-items: center;
    gap: 9px;
    flex: none;
  }
  .grow {
    flex: 1;
  }
  .hint {
    font-size: 11.5px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .time {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    min-width: 40px;
    text-align: right;
  }
  .where {
    flex: 1;
    min-width: 60px;
  }
  .real {
    min-width: 52px;
    height: 28px;
    border-radius: 9px;
    background: transparent;
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .real:hover {
    color: var(--text);
    background: color-mix(in srgb, var(--text) 7%, transparent);
  }
  .side {
    flex: none;
    width: 292px;
    padding: 18px;
    gap: 16px;
    overflow-y: auto;
  }
  .result {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 14px 10px;
    border-radius: 16px;
    box-shadow: var(--inset-sm);
    font-variant-numeric: tabular-nums;
  }
  .from {
    color: var(--muted);
    font-size: 12.5px;
    text-decoration: line-through;
    text-decoration-color: color-mix(in srgb, var(--muted) 60%, transparent);
  }
  .to {
    font-size: 25px;
    font-weight: 700;
    line-height: 1.15;
    color: var(--accent-text);
  }
  .result .badge {
    margin-top: 4px;
  }
  .score {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-top: 8px;
    font-size: 12px;
    text-align: center;
  }
  .score :global(svg) {
    flex: none;
    color: var(--accent-text);
  }
  .more {
    font-size: 11.5px;
    color: var(--muted);
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .lbl {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .seg.even {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: auto;
  }
  .seg.even button {
    padding: 6px 4px;
    font-size: 11.5px;
  }
  .formats {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .formats button {
    display: grid;
    grid-template-columns: 62px 1fr 62px;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 11px;
    border-radius: 11px;
    background: transparent;
    text-align: left;
    font-size: 12px;
  }
  .formats button:first-child {
    grid-template-columns: 1fr;
  }
  .formats button:hover:not(.on):not(:disabled) {
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }
  .formats button.on {
    box-shadow:
      var(--inset-sm),
      inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 60%, transparent);
  }
  .formats button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .formats b {
    font-weight: 600;
    white-space: nowrap;
  }
  .formats .b {
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
    white-space: nowrap;
    grid-column: 3;
  }
  .formats .spin {
    grid-column: 3;
    justify-self: end;
  }
  .meter {
    height: 6px;
    border-radius: 3px;
    box-shadow: var(--inset-sm);
    overflow: hidden;
  }
  .meter i {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: color-mix(in srgb, var(--accent) 70%, transparent);
  }
  .meter i.best {
    background: var(--ok);
  }
  .side .btn {
    justify-content: center;
  }
</style>
