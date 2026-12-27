<script lang="ts">
  /** Settings: a side menu of five pages; every change applies and is saved at once (store.set). */
  import Icon from "./Icon.svelte";
  import AboutCard from "./AboutCard.svelte";
  import LookCard from "./LookCard.svelte";
  import SettingsFrame from "./SettingsFrame.svelte";
  import Switch from "./Switch.svelte";
  import Select from "./Select.svelte";
  import Dialog from "./Dialog.svelte";
  import UpdateCard from "./UpdateCard.svelte";
  import { update } from "./update.svelte";
  import type { Key } from "./i18n";
  import type { Family, OnExists, Settings } from "./api";
  import { store, type Section } from "./store.svelte";
  import { percent, pctText, shortPath, size } from "./format";
  import { tr, trf, tx } from "./tr";

  const app = $derived(store.app!);
  const st = $derived(store.settings!);

  const PAGES: { id: Section; key: Key; icon: string }[] = [
    { id: "general", key: "secGeneral", icon: "gear" },
    { id: "files", key: "secFiles", icon: "folder" },
    { id: "speed", key: "secSpeed", icon: "bolt" },
    { id: "update", key: "secUpdates", icon: "update" },
    { id: "about", key: "secAbout", icon: "info" },
  ];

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

<SettingsFrame pages={PAGES} open={store.section} version="MediaSlim {app.version}" onopen={(id) => (store.section = id)}>
  {#if store.section === "general"}
    <LookCard look={{ language: st.language, theme: st.theme, design: store.design, accent: store.accent }} shown={store.theme} systemLang={store.systemLang} onpick={(c) => store.set(c)} />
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
    <AboutCard name="MediaSlim" icon="logo" version={app.version}>
      {#if app.saved.files}<p class="won"><Icon name="sparkle" size={14} />{trf("aboutSaved", { size: size(app.saved.bytes, store.lang), n: app.saved.files.toLocaleString(store.lang === "tr" ? "tr-TR" : "en-GB") })}</p>{/if}
    </AboutCard>
  {/if}
</SettingsFrame>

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
