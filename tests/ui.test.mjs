import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { lib, read, sentEvents, shared } from "./load.mjs";

const { dict, isKey, fill, t } = await lib("i18n");
const { notice } = await lib("notice");
const backend = await lib("backend");
const fmt = await lib("format");
const prefs = await lib("prefs");
const queue = await lib("queue");
const choices = await lib("choices");
const mock = await lib("mock");

const rustFiles = (dir) =>
  readdirSync(new URL(`../${dir}`, import.meta.url))
    .filter((f) => f.endsWith(".rs"))
    .map((f) => [`${dir}/${f}`, read(`${dir}/${f}`)]);
const app = rustFiles("src-tauri/src");
const engine = rustFiles("crates/mc-engine/src");
const code = (src) => src.split("#[cfg(test)]")[0];
const dir = (d, end = /\.(svelte|ts)$/) => readdirSync(new URL(`../${d}`, import.meta.url)).filter((f) => end.test(f)).map((f) => `${d}/${f}`);
const PAGES = ["src/routes/+page.svelte", "src/routes/toast/+page.svelte", "src/routes/menu/+page.svelte"];

// ---------------------------------------------------------------- the two sides of the bridge

test("the page offers exactly the commands lib.rs registers", () => {
  const src = read("src-tauri/src/lib.rs");
  const from = src.indexOf("generate_handler![");
  const block = src.slice(from, src.indexOf("])", from));
  const registered = [...block.matchAll(/(?:commands::)?(\w+),?\s*$/gm)].map((m) => m[1]).filter((n) => n !== "generate_handler");
  assert.deepEqual([...backend.COMMANDS].sort(), registered.sort());
});

test("the arguments the page passes are the ones the commands take", () => {
  // cli.rs has commands of its own with the same names
  const rust = [...app.filter(([f]) => /\/(commands|lib|tray)\.rs$/.test(f)).map(([, s]) => s), shared("app-shell/src/tray.rs"), shared("app-shell/src/window.rs"), shared("app-shell/src/update.rs")].join("\n");
  const camel = (s) => s.replace(/_(\w)/g, (_, c) => c.toUpperCase());
  const calls = [];
  for (const file of [...dir("src/lib").filter((f) => !f.endsWith("mock.ts")), ...PAGES]) {
    for (const m of read(file).matchAll(/(?:call|cmd)(?:<[^(]*>)?\("(\w+)", \{ ?((?:[^{}]|\{[^{}]*\})*?) ?\}\)/g)) {
      let depth = 0;
      const args = [...m[2]].reduce((out, c) => {
        if ("([{".includes(c)) depth++;
        if (")]}".includes(c)) depth--;
        if (c === "," && !depth) out.push("");
        else out[out.length - 1] += c;
        return out;
      }, [""]);
      calls.push([file, m[1], args.map((a) => a.trim().split(":")[0].trim()).filter(Boolean)]);
    }
  }
  assert.ok(calls.length > 25, `found ${calls.length}`);
  for (const [file, cmd, args] of calls) {
    const sig = rust.match(new RegExp(`#\\[tauri::command[^\\]]*\\]\\s*(?:pub )?(?:async )?fn ${cmd}(?:<[^(]*>)?\\(([^)]*)\\)`));
    assert.ok(sig, `${cmd} exists`);
    const takes = [...sig[1].matchAll(/(\w+): /g)].map((m) => camel(m[1])).filter((n) => !["app", "state", "window"].includes(n));
    assert.deepEqual([...args].sort(), takes.sort(), `${file}: ${cmd}`);
  }
});

test("the events the page listens to are the ones Rust sends", () => {
  const sent = sentEvents("mc");
  for (const name of Object.keys(backend).filter((k) => k.endsWith("_EVENT"))) assert.ok(sent.has(backend[name]), `${name} = ${backend[name]} is sent by Rust`);
});

/** Field names of a TypeScript interface. */
function tsFields(name) {
  const m = read("src/lib/api.ts").match(new RegExp(`export interface ${name} \\{([\\s\\S]*?)\\n\\}`));
  assert.ok(m, `api.ts: interface ${name}`);
  return [...m[1].matchAll(/^ {2}(\w+)\??:/gm)].map((x) => x[1]).sort();
}
function rustFields(rel, name) {
  const m = (rel.startsWith("app-shell/") ? shared : read)(rel).match(new RegExp(`pub struct ${name}(?:<[^>]*>)? \\{([\\s\\S]*?)\\n\\}`));
  assert.ok(m, `${rel}: struct ${name}`);
  return [...m[1].replace(/\/\/.*$/gm, "").matchAll(/pub (\w+):/g)].map((x) => x[1].replace(/_(\w)/g, (_, c) => c.toUpperCase())).sort();
}

test("the list, the run and the settings have the same fields on both sides", () => {
  const e = "crates/mc-engine/src/";
  for (const [ts, rel, name] of [["Item", `${e}item.rs`, "View"], ["Facts", `${e}item.rs`, "Facts"], ["Outcome", `${e}item.rs`, "Outcome"], ["Summary", `${e}lib.rs`, "Summary"], ["RunView", `${e}lib.rs`, "RunView"], ["Totals", `${e}lib.rs`, "Totals"], ["Changes", `${e}lib.rs`, "Changes"], ["Trim", "crates/mc-core/src/job.rs", "Trim"], ["Overrides", "crates/mc-core/src/job.rs", "Overrides"], ["Toast", "app-shell/src/toast.rs", "Toast"]]) {
    assert.deepEqual(tsFields(ts), rustFields(rel, name), ts);
  }
  const state = read("src-tauri/src/appstate.rs");
  const at = state.indexOf("pub const KEYS");
  const keys = [...state.slice(at, state.indexOf("];", at)).matchAll(/"(\w+)"/g)].map((m) => m[1]);
  assert.deepEqual(tsFields("Settings"), keys.sort());
  const accents = [...state.match(/ACCENTS: \[&str; \d+\] = \[([^\]]*)\]/)[1].matchAll(/"(\w+)"/g)].map((m) => m[1]);
  assert.deepEqual([...prefs.ACCENT_ORDER], accents);
});

test("the mock answers with the shapes the app sends", async () => {
  const m = mock.createMock("?lang=tr&scene=run");
  const s = await m.call("get_state");
  assert.deepEqual(Object.keys(s).sort(), tsFields("AppView"));
  assert.deepEqual(Object.keys(s.settings).sort(), tsFields("Settings"));
  const q = await m.call("queue", { since: 0 });
  assert.deepEqual(Object.keys(q).sort(), tsFields("Changes"));
  for (const i of q.items) assert.deepEqual(Object.keys(i).sort(), tsFields("Item"));
  assert.deepEqual(Object.keys(q.items[0].facts).sort(), tsFields("Facts"));
  assert.deepEqual(Object.keys(q.items[0].outcome).sort(), tsFields("Outcome"));
  assert.deepEqual(Object.keys(q.run).sort(), tsFields("RunView"));
});

// ---------------------------------------------------------------- the dictionary

test("English and Turkish have the same keys, none empty, and the same {placeholders}", () => {
  assert.deepEqual(Object.keys(dict.tr).sort(), Object.keys(dict.en).sort());
  const holes = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
  for (const k of Object.keys(dict.en)) {
    assert.ok(dict.en[k].trim() && dict.tr[k].trim(), `${k} has text`);
    assert.deepEqual(holes(dict.tr[k]), holes(dict.en[k]), `${k}: same placeholders`);
  }
});

test("every key the app sends to the page has a sentence in both languages", () => {
  const sent = new Set();
  for (const [file, src] of app) {
    if (/updater|updatestate|cli|tektik/.test(file)) continue;
    const body = code(src);
    for (const re of [/\bErr\("([a-z_]+)"(?:\.into\(\)|\.to_string\(\)|\))/g, /\bok_or(?:_else)?\((?:\|\| ?)?"([a-z_]+)"\)/g, /\bmap_err\(\|_\| "([a-z_]+)"(?:\.into\(\)|\.to_string\(\))?\)/g, /\bnotify(?:_path)?\([^,]+, "\w+", "([a-z_]+)"/g, /\("(?:info|success|warn|error)", "([a-z_]+)"\)/g, /"(ffmpeg_[a-z]+)"/g, /&'static str = "([a-z]+_[a-z_]+)"/g]) {
      for (const m of body.matchAll(re)) if (!["ffmpeg_download", "ffmpeg_cancel"].includes(m[1]) && !/_event$/.test(m[1])) sent.add(`${m[1]}\t${file}`);
    }
  }
  // (the comparison says what is wrong with a file in the list's words)
  const missing = [...sent].filter((s) => !isKey(s.split("\t")[0]) && !isKey(`tr_${s.split("\t")[0]}`));
  assert.deepEqual(missing, []);
  assert.ok(sent.size > 15, `found ${sent.size}`);
});

test("everything the engine cannot do has a sentence", () => {
  const keys = new Set();
  for (const [, src] of engine) for (const m of code(src).matchAll(/Trouble::new\(\s*"([a-z_]+)"/g)) keys.add(m[1]);
  assert.ok(keys.size >= 12, `found ${keys.size}`);
  for (const k of keys) {
    assert.ok(isKey(`tr_${k}`), k);
    assert.equal(queue.troubleText("tr", k), dict.tr[`tr_${k}`].replace(/ ?\({arg}\)/, ""), k);
  }
  assert.equal(queue.troubleText("tr", "failed|disk gitti"), "Küçültülemedi (disk gitti)");
  assert.equal(queue.troubleText("en", "ffmpeg_network"), dict.en.ffmpeg_network, "a command's own error");
  assert.equal(queue.troubleText("tr", "Erişim engellendi"), "Küçültülemedi (Erişim engellendi)", "Windows' words");
});

test("every key the page itself uses exists (a dynamic one too)", () => {
  for (const a of prefs.ACCENT_ORDER) assert.ok(isKey(`accent_${a}`), a);
  for (const p of choices.BUILT_IN) assert.ok(isKey(`pr_${p}`) && isKey(`pr_${p}Hint`), p);
  for (const s of queue.SORTS) assert.ok(isKey(`sort_${s}`), s);
  const used = new Set();
  for (const file of [...dir("src/lib"), ...PAGES]) {
    if (file.endsWith("i18n.ts")) continue;
    for (const m of read(file).matchAll(/"([a-zA-Z_]\w+)"/g)) used.add(m[1]);
    for (const m of read(file).matchAll(/say\("(?:info|success|warn|error)", "(\w+)"/g)) assert.ok(isKey(m[1]), `${file}: ${m[1]}`);
  }
  // and no sentence is there for nothing
  const fromRust = app.map(([, s]) => s).join("\n");
  const idle = Object.keys(dict.en).filter((k) => !used.has(k) && !/^(accent|pr|sort|tr|preset)_/.test(k) && !fromRust.includes(`"${k}"`) && !fromRust.includes(`"${k}|`));
  assert.deepEqual(idle, []);
});

test("the texts follow the family's rules: no angle brackets, no stray spaces, no other program's name", () => {
  for (const lang of ["en", "tr"]) {
    for (const [k, v] of Object.entries(dict[lang])) {
      assert.doesNotMatch(v, /[<>]/, `${lang}.${k} has no angle brackets`);
      assert.doesNotMatch(v, / {2}|\s$|^\s/, `${lang}.${k} has no stray spaces`);
      assert.doesNotMatch(v, /FlexiKey|PulseTray|Lumina|TransferTCP|DuoScreen/, `${lang}.${k}`);
    }
  }
  assert.equal(fill(t("tr", "menuUpdate"), { v: "2.0.1" }), "Güncelle · v2.0.1");
});

test("a notice about a run: how many, what was saved, what went wrong", () => {
  const MB = 1024 * 1024;
  assert.equal(notice("tr", "run_done", ["48", 312 * MB, 0, 402 * MB].join("\u0001")), "48 dosya hazır. 312 MB yer kazanıldı (%78).");
  assert.equal(notice("en", "run_partly", ["3", 0, 2, 5 * MB].join("\u0001")), "3 files are done, 2 failed. They were small already.");
  assert.equal(notice("tr", "explorer_started", "4"), "4 dosya küçültülüyor.");
  assert.equal(notice("tr", "Erişim engellendi. (os error 5)"), "Erişim engellendi. (os error 5)", "Windows' own words stay");
  assert.match(read("src-tauri/src/commands.rs"), /\\u\{1\}/, "Rust joins them the same way");
});

// ---------------------------------------------------------------- numbers and times

test("sizes, times and clocks in both languages", () => {
  assert.equal(fmt.size(800, "tr"), "800 B");
  assert.equal(fmt.size(1023.8 * 1024, "tr"), "1,00 MB", "never 1024 KB");
  assert.equal(fmt.size(1.25 * 1024 ** 3, "en"), "1.25 GB");
  assert.equal(fmt.size(-1, "en"), "—");
  assert.equal(fmt.duration(135, "tr"), "2 dk 15 sn");
  assert.equal(fmt.duration(1500, "en"), "25 min");
  assert.equal(fmt.clock(7), "0:07");
  assert.equal(fmt.clock(3723), "1:02:03");
  assert.equal(fmt.clock(62.46, "tr"), "1:02,5");
  assert.equal(fmt.clock(59.97, "en"), "1:00.0", "a rounded second carries over");
  assert.equal(fmt.parseClock("1:02,5"), 62.5);
  assert.equal(fmt.parseClock("62.5"), 62.5);
  assert.equal(fmt.parseClock("1:00:03"), 3603);
  for (const bad of ["", "abc", "1:", "1:2:3:4", "-5"]) assert.equal(fmt.parseClock(bad), null, bad);
  assert.equal(fmt.percent(0.9999), 99, "100 only when it is done");
  assert.equal(fmt.percentSaved(100, 28), 72);
  assert.equal(fmt.percentSaved(1000, 1), 99, "never all of it");
  assert.equal(fmt.percentSaved(1000, 999), 1, "a little is not nothing");
  assert.equal(fmt.percentSaved(100, 140), 0);
  assert.equal(fmt.baseName("C:\\a\\Tatil Fotoğrafları\\"), "Tatil Fotoğrafları");
  assert.equal(fmt.shortPath("C:\\Users\\Deniz\\Pictures\\Uzun bir klasör adı\\Tatil", 30), "…\\Uzun bir klasör adı\\Tatil");
});

// ---------------------------------------------------------------- the list

const row = (id, over = {}) => ({ id, path: `C:\\r\\${over.name ?? `f${id}`}`, name: `f${id}`, ext: "jpg", kind: "image", bytes: 1000, facts: null, overrides: null, make: "video", guess: null, guessing: false, status: "waiting", phase: "encode", done: 0, speed: null, left: null, outcome: null, trouble: null, ...over });

test("changes are merged in: replaced, gone and new rows; the others stay the same objects", () => {
  const old = [row(1), row(2), row(3)];
  const next = queue.merge(old, { full: false, items: [row(2, { done: 0.5 }), row(4)], gone: [3] });
  assert.deepEqual(next.map((i) => i.id), [1, 2, 4]);
  assert.equal(next[0], old[0]);
  assert.equal(next[1].done, 0.5);
  assert.equal(queue.merge(old, { full: false, items: [], gone: [] }), old, "nothing new, nothing drawn");
  assert.deepEqual(queue.merge(old, { full: true, items: [row(9)], gone: [] }).map((i) => i.id), [9]);
  assert.deepEqual(queue.merge(old, { full: false, items: [row(5)], gone: [5] }).map((i) => i.id), [1, 2, 3], "added and gone in between");
});

test("filter, search and order", () => {
  const all = [
    row(1, { name: "IMG_10.jpg", bytes: 50, guess: { bytes: 10, keep: false, score: null } }),
    row(2, { name: "IMG_2.jpg", bytes: 900, guess: { bytes: 880, keep: false, score: null } }),
    row(3, { name: "Işık.mp4", kind: "video", bytes: 400, status: "failed" }),
    row(4, { name: "ses.mp3", kind: "audio", bytes: 300, trouble: { key: "damaged", detail: "" } }),
  ];
  const ids = (...a) => queue.shown(all, ...a).map((i) => i.id);
  assert.deepEqual(ids("all", "added", ""), [1, 2, 3, 4]);
  assert.deepEqual(ids("all", "name", ""), [2, 1, 3, 4], "2 before 10");
  assert.deepEqual(ids("all", "size", ""), [2, 3, 4, 1]);
  assert.deepEqual(ids("all", "saving", "").slice(0, 2), [1, 2]);
  assert.deepEqual(ids("trouble", "added", ""), [3, 4]);
  assert.deepEqual(ids("video", "added", ""), [3]);
  assert.deepEqual(ids("all", "added", "ışık MP4"), [3], "Turkish letters, all words");
  assert.deepEqual(queue.counts(all), { all: 4, image: 2, video: 1, audio: 1, trouble: 2 });
});

test("only the rows on screen exist", () => {
  assert.deepEqual(queue.onScreen(5000, 0, 600, 74), [0, 15]);
  assert.deepEqual(queue.onScreen(5000, 74_000, 600, 74), [994, 1015]);
  assert.deepEqual(queue.onScreen(3, 0, 600, 74), [0, 3]);
  assert.deepEqual(queue.onScreen(3, 99_999, 600, 74), [3, 3], "the list became shorter");
});

test("clicks choose rows like in Explorer", () => {
  const ids = [1, 2, 3, 4, 5];
  const s = (now, anchor, id, how) => [...queue.select(ids, new Set(now), anchor, id, how)].sort();
  assert.deepEqual(s([1, 2], 1, 4, "only"), [4]);
  assert.deepEqual(s([1, 2], 1, 4, "too"), [1, 2, 4]);
  assert.deepEqual(s([1, 2], 1, 2, "too"), [1]);
  assert.deepEqual(s([], 4, 2, "upto"), [2, 3, 4]);
  assert.deepEqual(s([], null, 2, "upto"), [2], "no beginning yet");
});

test("what a row says about its size", () => {
  assert.equal(queue.resultOf(row(1)), null);
  assert.deepEqual(queue.resultOf(row(1, { guess: { bytes: 250, keep: false, score: null } })), { bytes: 250, saved: 75, sure: false });
  assert.deepEqual(queue.resultOf(row(1, { guess: { bytes: 1200, keep: true, score: null } })), { bytes: 1000, saved: 0, sure: false });
  assert.deepEqual(queue.resultOf(row(1, { status: "done", guess: { bytes: 250, keep: false }, outcome: { bytes: 300 } })), { bytes: 300, saved: 70, sure: true });
  assert.equal(queue.resultOf(row(1, { status: "failed", guess: { bytes: 250, keep: false } })), null, "a failed file promises nothing");
});

test("what a row says in words", () => {
  const facts = { w: 3840, h: 2160, seconds: 83.4, codec: "h264", fps: 29.97, kbps: 48000, hdr: true, sounds: 0, offline: false };
  const film = row(1, { kind: "video", ext: "mp4", facts });
  assert.equal(queue.factsText(film, "tr"), "3840 × 2160 · 1:23 · H.264 · 29,97 fps · sessiz · HDR");
  assert.equal(queue.factsText(row(1, { facts: { ...facts, offline: true } }), "tr"), "JPG · yalnızca bulutta");
  assert.equal(queue.stateText(film, "tr").text, "");
  assert.equal(queue.stateText({ ...film, status: "working", done: 0.634, left: 4, speed: 6.42 }, "tr").text, "Küçültülüyor · %63 · 4 sn kaldı · 6,4×");
  assert.equal(queue.stateText({ ...film, status: "working", phase: "look" }, "en").text, "Finding the best quality");
  assert.equal(queue.stateText({ ...film, status: "done", outcome: { w: 1920, h: 1080, how: "hevc nvenc", took: 21 } }, "tr").text, "Bitti · 1920 × 1080 · HEVC (NVENC) · 21 sn");
  assert.equal(queue.stateText({ ...film, status: "failed", trouble: { key: "disk_full", detail: "" } }, "tr").tone, "bad");
  assert.equal(queue.howText("copy", "tr"), "kayıpsız");
  assert.deepEqual(queue.exceptions({ trim: { start: 4, end: 71, total: 83 }, videoEdge: 1920, imageEdge: 1500, removeAudio: true, level: "small", make: "gif" }, "tr"), ["0:04 – 1:11", "→ GIF", "Küçük", "1080p", "1500 px", "Sessiz"]);
  assert.deepEqual(queue.exceptions({ videoEdge: null, fps: null }, "en"), ["Same as the Original", "Same as the Original"]);
});

test("the bar after a run", () => {
  const s = (o) => ({ files: 10, done: 0, kept: 0, skipped: 0, failed: 0, stopped: 0, before: 0, after: 0, took: 1, folder: null, ended: false, ...o });
  assert.deepEqual(queue.runWords(s({ done: 9, kept: 1 }), "tr"), { title: "10 dosya hazır", tone: "ok" });
  assert.equal(queue.runWords(s({ done: 8, failed: 2 }), "tr").tone, "warn");
  assert.deepEqual(queue.runWords(s({ failed: 10 }), "en"), { title: "None of the files could be made smaller", tone: "bad" });
  assert.equal(queue.runWords(s({ done: 4, stopped: 6, ended: true }), "tr").title, "Durduruldu: 10 dosyanın 4 tanesi hazır");
  assert.equal(queue.runWords(s({ skipped: 10 }), "tr").tone, "");
});

// ---------------------------------------------------------------- the settings beside the list

test("sizes of pictures: config.json's words and the list", () => {
  assert.equal(choices.edgeOf("Orijinal"), null);
  assert.equal(choices.edgeOf("1080p"), 1920);
  assert.equal(choices.edgeOf("1284px"), 1284);
  assert.equal(choices.edgeOf("garbage"), null);
  assert.equal(choices.resOf(1920, true), "1080p");
  assert.equal(choices.resOf(1920, false), "1920px");
  assert.equal(choices.resOf(null, true), "Orijinal");
  const own = choices.edgeChoices(1284, true, "tr").map((c) => c.value);
  assert.deepEqual(own, [null, 3840, 2560, 1920, 1284, 1280, 854, choices.CUSTOM]);
  // the same words as the engine's
  const rust = read("crates/mc-core/src/profiles.rs");
  for (const w of ["480p", "720p", "1080p", "1440p", "2160p"]) assert.ok(rust.includes(`"${w}"`), w);
});

test("a size limit is read the way it is written", () => {
  assert.equal(choices.parseLimit("25 MB"), "25mb");
  assert.equal(choices.parseLimit("7,5"), "7.5mb");
  assert.equal(choices.parseLimit("500 kb"), "0.5mb");
  for (const bad of ["", "abc", "0", "5 GBB", "-3"]) assert.equal(choices.parseLimit(bad), null, bad);
  assert.equal(choices.limitName("7.5mb", "tr"), "7,5 MB");
  assert.equal(choices.limitName("0.5mb", "tr"), "500 KB");
  assert.equal(choices.limitName("discord", "tr"), "10 MB");
});

test("rates and what the closed parts say", async () => {
  assert.equal(choices.bitrateName("2500k", "tr"), "2,5 Mbps");
  assert.equal(choices.bitrateName("128k", "tr"), "128 kbps");
  assert.deepEqual(choices.rateChoices("3000k", true, "tr").map((c) => c.value).slice(0, 7), ["auto", "40000k", "20000k", "12000k", "8000k", "5000k", "3000k"], "the user's own one stands in its place");
  const { settings } = await mock.createMock("?lang=tr").call("get_state");
  const s = choices.sums(settings, "tr", "D:\\Çıktı\\Küçükler");
  assert.equal(s.film, "HEVC · 1080p");
  assert.equal(s.photo, "aynı biçim · aslının boyutu");
  assert.equal(s.output, "Küçükler");
  assert.equal(choices.sums({ ...settings, output_mode: "replace" }, "tr", "D:\\x").output, "Aslının Yerine");
  assert.equal(choices.sums({ ...settings, quality_mode: "manual" }, "tr").quality, "CRF 24 · Otomatik");
});

test("the ready settings are the ones the core knows", () => {
  const rust = read("crates/mc-core/src/profiles.rs");
  const at = rust.indexOf("BUILT_IN");
  const known = [...rust.slice(at, rust.indexOf("];", at)).matchAll(/"([a-z]+)"/g)].map((m) => m[1]);
  assert.deepEqual([...choices.BUILT_IN].sort(), known.sort());
});

// ---------------------------------------------------------------- the windows

test("every icon a page names exists", () => {
  const icon = read("src/lib/Icon.svelte");
  const has = (n, where) => assert.match(icon, new RegExp(`^ {4}${n}: '`, "m"), `${where}: ${n}`);
  for (const file of [...dir("src/lib", /\.svelte$/), ...PAGES]) {
    const src = read(file);
    for (const tag of src.matchAll(/<Icon name=(?:"(\w+)"|\{((?:[^{}]|\{[^{}]*\})*)\})/g)) {
      const names = tag[1] ? [tag[1]] : [...tag[2].matchAll(/[?:] ?"(\w+)"/g)].map((m) => m[1]);
      for (const n of names) has(n, file);
    }
    for (const m of src.matchAll(/\bicon[:=] ?"(\w+)"/g)) has(m[1], file);
  }
  for (const n of Object.values(choices.PRESET_ICON)) has(n, "choices.ts");
});

test("every page sets the look and only the main window loads the store", () => {
  for (const page of PAGES.slice(1)) {
    const src = read(page);
    assert.doesNotMatch(src, /store\.svelte|#lib\/tr\.ts/, `${page} stands alone`);
    assert.match(src, /applyLook\(document\.documentElement,/, `${page} dresses itself`);
  }
  for (const f of ["Icon.svelte", "notice.ts"]) assert.doesNotMatch(read(`src/lib/${f}`), /store\.svelte|"\.\/tr"/, f);
});

test("what comes from files or the server never becomes markup", () => {
  for (const f of [...dir("src/lib", /\.svelte$/), ...PAGES]) if (!f.endsWith("Icon.svelte")) assert.doesNotMatch(read(f).replace(/<!--[\s\S]*?-->/g, ""), /\{@html/, f);
});

test("the production build never contains the mock", () => {
  assert.match(read("src/lib/backend.ts"), /else if \(import\.meta\.env\.DEV\) \{\s*chosen = import\("\.\/mock"\)/);
});
