<script lang="ts">
  /** Settings: a side menu of five pages; every change applies and is saved at once (store.set). */
  import Icon from "./Icon.svelte";
  import Switch from "./Switch.svelte";
  import Select from "./Select.svelte";
  import Dialog from "./Dialog.svelte";
  import UpdateCard from "./UpdateCard.svelte";
  import { update } from "./update.svelte";
  import type { Key } from "./i18n";
  import type { Family, OnExists, Settings } from "./api";
  import { store, SECTIONS, type Section } from "./store.svelte";
  import { ACCENTS, ACCENT_ORDER, DESIGNS, LANG_PREFS, THEME_MODES, langChoiceLabel } from "./prefs";
  import { percent, pctText, shortPath, size } from "./format";
  import { tip } from "./tip.svelte";
  import { tr, trf, tx } from "./tr";

  const app = $derived(store.app!);
  const st = $derived(store.settings!);

  const SECTION: Record<Section, { key: Key; icon: string }> = {
    general: { key: "secGeneral", icon: "gear" },
    files: { key: "secFiles", icon: "folder" },
    speed: { key: "secSpeed", icon: "bolt" },
    update: { key: "secUpdates", icon: "update" },
    about: { key: "secAbout", icon: "info" },
  };
  const THEME_KEY: Record<string, Key> = { system: "themeSystem", dark: "themeDark", light: "themeLight" };
  const DESIGN_KEY: Record<string, Key> = { neumorphic: "designNeu", glass: "designGlass" };

  // ---------------------------------------------------------------- files

  const EXISTS: { id: OnExists; key: Key }[] = [
    { id: "skip", key: "onExistsSkip" },
    { id: "rename", key: "onExistsRename" },
    { id: "overwrite", key: "onExistsOverwrite" },
  ];
  const TYPES: { id: Settings["file_type"]; key: Key }[] = [
    { id: "all", key: "fAll" },
    { id: "images", key: "fImages" },
    { id: "videos", key: "fVideos" },
    { id: "audio", key: "fSounds" },
  ];
  /** Saves itself when the field is left. */
  let suffix = $state(store.settings?.beside_suffix ?? "");
  const suffixOk = $derived(!/[\\/:*?"<>|]/.test(suffix));
  function saveSuffix() {
    if (suffixOk && suffix !== st.beside_suffix) void store.set({ beside_suffix: suffix });
  }
  async function watch(on: boolean) {
    if (on && !st.watch_folder && !(await store.cmd<string | null>("pick_folder", { purpose: "watch" }))) return;
    await store.set({ watch_on: on });
  }

  // ---------------------------------------------------------------- performance

  const FAMILY: Record<Family, string> = { nvenc: "NVIDIA (NVENC)", amf: "AMD (AMF)", qsv: "Intel (Quick Sync)", cpu: "" };
  const familyName = (f: Family) => FAMILY[f] || tr("cpu");
  const cards = $derived(app.hardware?.cards.filter((c) => c.family) ?? []);
  const makers = $derived([
    { value: "auto" as const, label: tr("auto") },
    ...(app.hardware?.works.filter((f) => f !== "cpu") ?? []).map((f) => ({ value: f, label: familyName(f) })),
    { value: "cpu" as const, label: tr("cpu") },
    // chosen once, not there now
    ...(app.hardware && st.gpu_mode !== "auto" && st.gpu_mode !== "cpu" && !app.hardware.works.includes(st.gpu_mode) ? [{ value: st.gpu_mode, label: familyName(st.gpu_mode), disabled: true }] : []),
  ]);
  const PRESETS = ["superfast", "veryfast", "faster", "fast", "medium", "slow", "slower"] as const;

  let asking = $state(false);
  async function reset() {
    asking = false;
    if ((await store.cmd("reset_settings")) === undefined) return;
    await store.refresh();
    suffix = st.beside_suffix;
    store.say("success", "reset_done");
  }

  // ---------------------------------------------------------------- updates

  const checkLine = $derived.by((): { text: string; tone: string } | null => {
    const u = update.status;
    switch (update.check) {
      case "checking":
        return { text: tr("checking"), tone: "" };
      case "upToDate":
        return { text: "✓  " + trf("upToDate", { v: u?.current ?? app.version }), tone: "tone-ok" };
      case "failed":
        return { text: "✕  " + tr("checkFailed"), tone: "tone-bad" };
      case "dev":
        return { text: tr("devBuild"), tone: "" };
      case "offer":
        return u?.offer ? { text: trf("offerFound", { v: u.offer.version }), tone: "tone-ok" } : null;
    }
    if (u?.dev) return { text: tr("devBuild"), tone: "" };
    if (u?.updatedFrom && !u.offer) return { text: "✓  " + trf("updatedNote", { from: u.updatedFrom, to: u.current }), tone: "tone-ok" };
    return null;
  });
</script>

<div class="settings">
  <nav class="side" aria-label={tr("settings")}>
    {#each SECTIONS as sec (sec)}
      <button class={{ on: store.section === sec }} aria-current={store.section === sec ? "page" : undefined} onclick={() => (store.section = sec)}>
        <Icon name={SECTION[sec].icon} size={16} />
        <span>{tr(SECTION[sec].key)}</span>
      </button>
    {/each}
    <span class="grow"></span>
    <p class="ver">MediaCompressor {app.version}</p>
  </nav>

  <div class="pages">
    {#if store.section === "general"}
      <section class="card">
        <h3 class="card-title"><Icon name="palette" size={15} />{tr("groupLook")}</h3>
        <div class="row">
          <div class="lbl"><b>{tr("language")}</b></div>
          <div class="seg">
            {#each LANG_PREFS as l (l)}
              <button class={{ on: st.language === l }} onclick={() => store.set({ language: l })}>{langChoiceLabel(l, tr("langAuto"), store.systemLang)}</button>
            {/each}
          </div>
        </div>
        <div class="row">
          <div class="lbl"><b>{tr("theme")}</b></div>
          <div class="seg">
            {#each THEME_MODES as m (m)}
              <button class={{ on: st.theme === m }} onclick={() => store.set({ theme: m })}>
                <Icon name={m === "system" ? "monitor" : m === "dark" ? "moon" : "sun"} size={13} />&nbsp;{tr(THEME_KEY[m])}
              </button>
            {/each}
          </div>
        </div>
        <div class="row col">
          <div class="lbl">
            <b>{tr("design")}</b>
            <small>{tr("designHint")}</small>
          </div>
          <div class="designs" role="radiogroup" aria-label={tr("design")}>
            {#each DESIGNS as d (d)}
              <button class={[`design ${d}`, { on: store.design === d }]} role="radio" aria-checked={store.design === d} onclick={() => store.set({ design: d })}>
                <span class="mini {d}" aria-hidden="true">
                  <i class="m-card"><i class="m-cap"></i><i class="m-cap"></i><i class="m-line"></i></i>
                  <i class="m-card small"><i class="m-line"></i></i>
                </span>
                <span class="dname">{#if store.design === d}<Icon name="check" size={13} />{/if}{tr(DESIGN_KEY[d])}</span>
              </button>
            {/each}
          </div>
        </div>
        <div class="row col">
          <div class="lbl"><b>{tr("accent")}</b></div>
          <div class="swatches" role="radiogroup" aria-label={tr("accent")}>
            {#each ACCENT_ORDER as a (a)}
              <button
                class={["sw", { on: store.accent === a }]}
                role="radio"
                aria-checked={store.accent === a}
                aria-label={tr(`accent_${a}` as Key)}
                {@attach tip(() => tr(`accent_${a}` as Key))}
                style:--c={ACCENTS[a][store.theme].accent}
                onclick={() => store.set({ accent: a })}
              >{#if store.accent === a}<Icon name="check" size={14} />{/if}</button>
            {/each}
          </div>
        </div>
      </section>
      <section class="card">
        <h3 class="card-title"><Icon name="rocket" size={15} />{tr("groupStart")}</h3>
        <Switch checked={app.autostart} label={tr("startAtLogin")} hint={tr("startAtLoginHint")} onchange={(v) => store.cmd("set_autostart", { enabled: v })} />
        <Switch checked={st.show_notifications} label={tr("showNotifications")} hint={tr("showNotificationsHint")} onchange={(v) => store.set({ show_notifications: v })} />
        <Switch checked={app.shellMenu} label={tr("shellMenu")} hint={tr("shellMenuHint")} onchange={(v) => store.cmd("set_shell_menu", { enabled: v })} />
      </section>
      <section class="card">
        <div class="row">
          <div class="lbl"><b>{tr("groupReset")}</b><small>{tr("resetHint")}</small></div>
          <button class="btn" onclick={() => (asking = true)}><Icon name="undo" size={15} />{tr("resetSettings")}</button>
        </div>
      </section>
    {:else if store.section === "files"}
      <section class="card">
        <h3 class="card-title"><Icon name="save" size={15} />{tr("groupResults")}</h3>
        <div class="row">
          <div class="lbl"><b>{tr("onExists")}</b><small>{tr("onExistsHint")}</small></div>
          <div class="seg">
            {#each EXISTS as e (e.id)}<button class={{ on: st.on_exists === e.id }} onclick={() => store.set({ on_exists: e.id })}>{tr(e.key)}</button>{/each}
          </div>
        </div>
        <div class="row">
          <div class="lbl"><b>{tr("suffix")}</b><small class={suffixOk ? "" : "tone-bad"}>{suffixOk ? tr("suffixHint") : tr("invalid_suffix")}</small></div>
          <input class={["field short", { bad: !suffixOk }]} bind:value={suffix} placeholder={app.suffix} maxlength="40" spellcheck="false" aria-label={tr("suffix")} onblur={saveSuffix} onkeydown={(e) => e.key === "Enter" && saveSuffix()} />
        </div>
        <Switch checked={st.keep_dates} label={tr("keepDates")} hint={tr("keepDatesHint")} onchange={(v) => store.set({ keep_dates: v })} />
        <Switch checked={st.open_output_when_done} label={tr("openWhenDone")} hint={tr("openWhenDoneHint")} onchange={(v) => store.set({ open_output_when_done: v })} />
      </section>
      <section class="card">
        <h3 class="card-title"><Icon name="plus" size={15} />{tr("groupAdding")}</h3>
        <Switch checked={st.scan_subfolders} label={tr("subfolders")} hint={tr("subfoldersHint")} onchange={(v) => store.set({ scan_subfolders: v })} />
        <div class="row">
          <div class="lbl"><b>{tr("fileTypes")}</b></div>
          <div class="seg">
            {#each TYPES as y (y.id)}<button class={{ on: st.file_type === y.id }} onclick={() => store.set({ file_type: y.id })}>{tr(y.key)}</button>{/each}
          </div>
        </div>
      </section>
      <section class="card">
        <h3 class="card-title"><Icon name="eye" size={15} />{tr("groupWatch")}</h3>
        <Switch checked={st.watch_on} label={tr("watchOn")} hint={tr("watchHint")} onchange={watch} />
        <div class="row">
          <div class="lbl">
            {#if st.watch_folder}
              <b class="mono path">{shortPath(st.watch_folder, 64)}</b>
              {#if st.watch_on}<small class={app.watch.missing ? "tone-bad" : app.watch.taken ? "tone-ok" : ""}>{app.watch.missing ? tr("watchMissing") : trf("watchTaken", { n: app.watch.taken })}</small>{/if}
            {:else}
              <small>{tr("watchNone")}</small>
            {/if}
          </div>
          <button class="btn" onclick={() => store.cmd("pick_folder", { purpose: "watch" })}><Icon name="folder" size={15} />{tr("chooseFolder")}</button>
        </div>
      </section>
      <section class="card">
        <h3 class="card-title"><Icon name="file" size={15} />{tr("groupData")}</h3>
        <div class="row">
          <div class="lbl"><b>{tr("aboutData")}</b><small class="mono path">{app.dataDir}</small></div>
          <button class="btn" onclick={() => store.cmd("open_data_folder")}><Icon name="folder" size={15} />{tr("openDataFolder")}</button>
        </div>
      </section>
    {:else if store.section === "speed"}
      <section class="card">
        <h3 class="card-title"><Icon name="chip" size={15} />{tr("groupCards")}</h3>
        {#if !app.hardware}
          <p class="note"><span class="spin"></span>&nbsp; {tr("cardsLooking")}</p>
        {:else}
          {#if cards.length}
            <ul class="cards">
              {#each cards as c (c.name)}
                {const works = $derived(!!c.family && app.hardware.works.includes(c.family))}
                <li class={{ works }}><Icon name={works ? "check" : "x"} size={14} /><b>{c.name}</b><small>{c.family ? familyName(c.family) : ""}</small></li>
              {/each}
            </ul>
          {:else}
            <p class="note">{tr("cardsNone")}</p>
          {/if}
          <div class="row">
            <div class="lbl"><b>{tr("makeWith")}</b><small>{trf("makeWithHint", { name: familyName(app.hardware.auto) })} {tr("cpuHint")}</small></div>
            <div class="pick"><Select value={st.gpu_mode} choices={makers} label={tr("makeWith")} onchange={(v) => store.set({ gpu_mode: v })} /></div>
          </div>
        {/if}
        <div class="row">
          <div class="lbl"><b>{tr("parallel")}</b><small>{tr("parallelHint")}</small></div>
          <div class="seg">
            {#each [0, 1, 2, 3, 4] as n (n)}<button class={{ on: st.parallel_videos === n }} onclick={() => store.set({ parallel_videos: n })}>{n || tr("auto")}</button>{/each}
          </div>
        </div>
        <Switch checked={st.calm} label={tr("calm")} hint={tr("calmHint")} onchange={(v) => store.set({ calm: v })} />
        <div class="row">
          <div class="lbl"><b>{tr("encoderPreset")}</b><small>{tr("encoderPresetHint")}</small></div>
          <div class="pick"><Select value={st.preset} choices={PRESETS.map((p) => ({ value: p, label: tr(`preset_${p}`) }))} label={tr("encoderPreset")} onchange={(v) => store.set({ preset: v })} /></div>
        </div>
      </section>
      <section class="card">
        <h3 class="card-title"><Icon name="gauge" size={15} />{tr("groupEstimate")}</h3>
        <Switch checked={st.estimate} label={tr("estimate")} hint={tr("estimateHint")} onchange={(v) => store.set({ estimate: v })} />
      </section>
      <section class="card">
        <h3 class="card-title"><Icon name="video" size={15} />{tr("groupFfmpeg")}</h3>
        <div class="row">
          <div class="lbl">
            {#if app.ffmpeg.state === "found"}
              <b class="tone-ok">✓&nbsp; {tr("ffFound")}</b><small class="mono path">{app.ffmpeg.path}</small>
            {:else if app.ffmpeg.state === "loading"}
              <b>{trf("ffLoading", { pct: pctText(percent(app.ffmpeg.done ?? 0), store.lang) })}</b>
            {:else if app.ffmpeg.state === "looking"}
              <b>{tr("ffLooking")}</b>
            {:else}
              <b class="tone-bad">{app.ffmpeg.error ? tx(app.ffmpeg.error) : tr("ffMissing")}</b>
            {/if}
          </div>
          {#if app.ffmpeg.state === "missing" || app.ffmpeg.state === "failed"}
            <button class="btn primary" onclick={() => store.cmd("ffmpeg_download", { thenStart: false })}><Icon name="download" size={15} />{tr("ffGet")}</button>
          {:else if app.ffmpeg.state === "loading"}
            <button class="btn" onclick={() => store.cmd("ffmpeg_cancel")}>{tr("cancel")}</button>
          {/if}
        </div>
      </section>
    {:else if store.section === "update"}
      {#if update.offer}
        <UpdateCard leave={() => (store.view = "main")} />
      {/if}
      <section class="card">
        <h3 class="card-title"><Icon name="update" size={15} />{tr("groupUpdates")}</h3>
        <div class="row">
          <div class="lbl">
            <b>{trf("aboutVersion", { v: update.status?.current ?? app.version })}</b>
            {#if checkLine}<small class={checkLine.tone}>{checkLine.text}</small>{/if}
          </div>
          <button class="btn" disabled={update.check === "checking"} onclick={() => update.checkNow()}>
            {#if update.check === "checking"}<span class="spin" aria-hidden="true"></span>{:else}<Icon name="refresh" size={15} />{/if}
            {update.check === "checking" ? tr("checking") : tr("checkUpdates")}
          </button>
        </div>
        <Switch checked={st.auto_update_check} label={tr("autoCheck")} hint={tr("autoCheckHint")} onchange={(v) => store.set({ auto_update_check: v })} />
        <Switch checked={st.auto_update_install} disabled={!st.auto_update_check} label={tr("autoInstall")} hint={tr("autoInstallHint")} onchange={(v) => store.set({ auto_update_install: v })} />
      </section>
    {:else}
      <section class="card about">
        <span class="biglogo" aria-hidden="true"><Icon name="logo" size={34} /></span>
        <h2>{tr("appName")}</h2>
        <p class="sub">{tr("appSub")}</p>
        <p class="muted">{trf("aboutVersion", { v: app.version })}</p>
        <p class="desc">{tr("aboutText")}</p>
        {#if app.saved.files}<p class="won"><Icon name="sparkle" size={14} />{trf("aboutSaved", { size: size(app.saved.bytes, store.lang), n: app.saved.files.toLocaleString(store.lang === "tr" ? "tr-TR" : "en-GB") })}</p>{/if}
        <div class="btns">
          <button class="btn" onclick={() => store.cmd("open_link", { url: "https://macik.com.tr" })}><Icon name="globe" size={15} />{tr("aboutWebsite")}</button>
        </div>
        <p class="hint">{tr("aboutLicense")}</p>
      </section>
    {/if}
  </div>
</div>

{#if asking}
  <Dialog title={tr("resetSettings")} icon="undo" onClose={() => (asking = false)}>
    <p>{tr("resetAsk")}</p>
    <p class="hint">{tr("resetHint")}</p>
    {#snippet actions()}
      <button class="btn" onclick={() => (asking = false)}>{tr("cancel")}</button>
      <button class="btn danger" onclick={reset}>{tr("resetYes")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .settings {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 18px;
    padding: 6px 22px 0;
  }
  .side {
    flex: none;
    width: 196px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px;
    margin-bottom: 18px;
    border-radius: 18px;
    box-shadow: var(--inset-sm);
  }
  .side button {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 38px;
    padding: 0 12px;
    border-radius: 11px;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
    text-align: left;
    transition:
      color 0.15s,
      box-shadow 0.15s;
  }
  .side button:hover:not(.on) {
    color: var(--text);
  }
  .side button.on {
    color: var(--text);
    background: var(--bg);
    box-shadow: var(--raised-sm);
  }
  .side button.on :global(svg) {
    color: var(--accent-text);
  }
  .ver {
    font-size: 11.5px;
    color: var(--muted);
    padding: 6px 12px;
  }
  .grow {
    flex: 1;
  }
  .pages {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 18px;
    /* the soft shadows of the cards need room on every side of what scrolls */
    margin: -6px -16px 0 -14px;
    padding: 8px 16px 24px 14px;
  }
  .card {
    gap: 2px;
  }
  .card-title {
    margin-bottom: 4px;
  }
  /* the on/off rows (Switch) breathe like the other rows */
  .card > :global(label.row) {
    padding: 8px 0;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 10px 0;
  }
  .row.col {
    flex-direction: column;
    flex-wrap: nowrap;
    align-items: stretch;
  }
  .row.col .lbl {
    flex: none;
  }
  .lbl {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1 1 200px;
    min-width: 0;
  }
  .lbl b {
    font-weight: 600;
  }
  .lbl small,
  .note {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.4;
  }
  .lbl small.tone-ok,
  .note.tone-ok {
    color: var(--ok-text);
  }
  .lbl small.tone-bad,
  .note.tone-bad {
    color: var(--bad-text);
  }
  .note.tone-warn {
    color: var(--warn-text);
  }
  .seg button {
    display: inline-flex;
    align-items: center;
  }
  .path {
    overflow-wrap: anywhere;
    font-size: 11.5px;
  }
  .btns {
    display: flex;
    gap: 8px;
  }

  /* the two designs, drawn small */
  .designs {
    display: flex;
    gap: 14px;
    flex-wrap: wrap;
  }
  .design {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px 8px 10px;
    border-radius: 16px;
    box-shadow: var(--raised-sm);
    background: var(--bg);
    transition: box-shadow 0.15s;
  }
  .design.on {
    box-shadow:
      var(--inset-sm),
      inset 0 0 0 2px color-mix(in srgb, var(--accent) 65%, transparent);
  }
  .dname {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    font-size: 12.5px;
    font-weight: 600;
  }
  .design.on .dname {
    color: var(--accent-text);
  }
  .mini {
    position: relative;
    display: flex;
    gap: 8px;
    align-items: flex-start;
    width: 150px;
    height: 78px;
    padding: 12px;
    border-radius: 11px;
    overflow: hidden;
  }
  .mini.neumorphic {
    background: var(--mini-bg);
  }
  .mini.glass {
    background:
      radial-gradient(70px 60px at 0% 0%, rgba(120, 168, 255, 0.55), transparent 70%),
      radial-gradient(70px 60px at 100% 100%, rgba(108, 222, 190, 0.5), transparent 70%),
      radial-gradient(60px 50px at 100% 0%, rgba(190, 154, 255, 0.45), transparent 70%),
      var(--mini-bg);
  }
  .settings {
    --mini-bg: #e0e0e0;
    --mini-hi: #ffffff;
    --mini-lo: #bdbdbd;
  }
  :global(:root[data-theme="dark"]) .settings {
    --mini-bg: #2a2a2a;
    --mini-hi: #363636;
    --mini-lo: #1b1b1b;
  }
  .m-card {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    align-content: flex-start;
    width: 78px;
    height: 54px;
    padding: 7px;
    border-radius: 8px;
  }
  .m-card.small {
    width: 36px;
    height: 36px;
  }
  .mini.neumorphic .m-card {
    background: var(--mini-bg);
    box-shadow:
      3px 3px 6px var(--mini-lo),
      -3px -3px 6px var(--mini-hi);
  }
  .mini.glass .m-card {
    background: linear-gradient(150deg, rgba(255, 255, 255, 0.55), rgba(255, 255, 255, 0.22));
    box-shadow:
      inset 0 0 0 1px rgba(255, 255, 255, 0.6),
      0 4px 10px -4px rgba(0, 0, 0, 0.3);
  }
  :global(:root[data-theme="dark"]) .mini.glass .m-card {
    background: linear-gradient(150deg, rgba(255, 255, 255, 0.14), rgba(255, 255, 255, 0.05));
    box-shadow:
      inset 0 0 0 1px rgba(255, 255, 255, 0.14),
      0 4px 10px -4px rgba(0, 0, 0, 0.6);
  }
  .m-cap {
    width: 16px;
    height: 14px;
    border-radius: 4px;
    background: var(--accent);
    opacity: 0.85;
  }
  .m-line {
    width: 100%;
    height: 5px;
    border-radius: 3px;
    background: color-mix(in srgb, var(--text) 28%, transparent);
  }

  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .sw {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--c);
    color: #141414;
    box-shadow:
      var(--raised-sm),
      inset 0 0 0 3px color-mix(in srgb, white 25%, transparent);
    transition: transform 0.12s;
  }
  .sw:hover {
    transform: scale(1.08);
  }
  .sw.on {
    box-shadow:
      0 0 0 3px var(--bg),
      0 0 0 5px var(--c);
  }

  .about {
    align-items: center;
    text-align: center;
    gap: 8px;
    padding: 28px 18px;
  }
  .biglogo {
    width: 64px;
    height: 64px;
    border-radius: 20px;
    display: grid;
    place-items: center;
    color: var(--accent-text);
    box-shadow: var(--raised);
    margin-bottom: 6px;
  }
  .about h2 {
    font-size: 20px;
  }
  .about .sub {
    font-weight: 600;
    color: var(--accent-text);
  }
  .about .desc {
    max-width: 460px;
    line-height: 1.5;
  }

  .path-field {
    flex: 1;
    display: flex;
    align-items: center;
    overflow: hidden;
    white-space: nowrap;
    font-size: 11.5px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .line .field {
    flex: 1 1 200px;
  }
  .num.field {
    flex: none;
    width: 92px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .unit {
    align-self: center;
    font-size: 12px;
    color: var(--muted);
  }
  .short.field {
    flex: none;
    width: 190px;
  }
  .pick {
    flex: none;
    width: 190px;
  }
  .cards {
    list-style: none;
    padding: 0;
    margin: 6px 0;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .cards li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 12px;
    box-shadow: var(--inset-sm);
  }
  .cards li :global(svg) {
    color: var(--muted);
  }
  .cards li.works :global(svg) {
    color: var(--ok-text);
  }
  .cards b {
    flex: 1;
    font-weight: 600;
  }
  .cards small {
    font-size: 12px;
    color: var(--muted);
  }
  .won {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 7px 15px;
    border-radius: 16px;
    font-weight: 600;
    color: var(--ok-text);
    box-shadow: var(--inset-sm);
  }
</style>
