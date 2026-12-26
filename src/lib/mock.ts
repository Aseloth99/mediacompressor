/**
 * The app's answers without the app: for `npm run dev` in a browser and for screenshots. The scene comes from the URL
 * (?scene=run&theme=dark&design=glass&lang=en…). Never part of a production build (backend.ts).
 */
import type { AppView, Changes, Item, ImageSides, FilmSides, Kind, Overrides, Settings, Summary, Toast, UpdateStatus } from "./api";
import type { Backend } from "./backend";
import { menuStateFrom } from "./traymenu";

const MB = 1024 * 1024;
type Scene = "list" | "run" | "paused" | "done" | "partly" | "empty" | "many" | "noffmpeg" | "loading" | "welcome";

const settings = (q: URLSearchParams): Settings => ({
  language: (q.get("lang") as Settings["language"]) ?? "tr",
  theme: (q.get("theme") as Settings["theme"]) ?? "light",
  accent: (q.get("accent") as Settings["accent"]) ?? "cyan",
  design: (q.get("design") as Settings["design"]) ?? "neumorphic",
  show_notifications: true,
  auto_update_check: true,
  auto_update_install: false,
  dismissed_notice: "",
  welcomed: q.get("scene") !== "welcome",
  quality_mode: q.get("manual") !== null ? "manual" : "smart",
  quality_level: "balanced",
  codec: "hevc",
  bitrate: "auto",
  crf: 24,
  preset: "slow",
  video_res: "1080p",
  fps: null,
  audio_bitrate: "128k",
  remove_audio: false,
  gif_output: "video",
  audio_format: "aac",
  image_res: "Orijinal",
  image_format: "original",
  image_quality: 80,
  image_quality_auto: true,
  metadata: "keep",
  target_size: "off",
  keep_dates: true,
  output_mode: (q.get("output") as Settings["output_mode"]) ?? "folder",
  beside_suffix: "",
  on_exists: "skip",
  gpu_mode: "auto",
  calm: true,
  parallel_videos: 0,
  file_type: "all",
  scan_subfolders: true,
  estimate: true,
  open_output_when_done: false,
  last_output: "",
  watch_folder: "D:\\Telefon\\Kamera",
  watch_on: true,
  left_panel_collapsed: q.get("collapsed") !== null,
});

let nextId = 1;
type Part = Partial<Omit<Item, "facts">> & { facts?: Partial<NonNullable<Item["facts"]>> | null };
function item(name: string, kind: Kind, mb: number, to: number | null, more: Part = {}): Item {
  const { facts, ...rest } = more;
  const bytes = Math.round(mb * MB);
  return {
    id: nextId++,
    path: `C:\\Users\\Deniz\\Pictures\\Tatil\\${name}`,
    name,
    folder: "C:\\Users\\Deniz\\Pictures\\Tatil",
    ext: name.split(".").at(-1)!.toLowerCase(),
    kind,
    bytes,
    facts: facts === null ? null : { w: 0, h: 0, seconds: 0, codec: "", fps: null, kbps: null, hdr: false, sounds: kind === "image" ? 0 : 1, offline: false, ...facts },
    overrides: null,
    make: kind === "audio" ? "audio" : "video",
    guess: to === null ? null : { bytes: Math.round(to * MB), keep: to >= mb, score: null },
    guessing: false,
    status: "waiting",
    phase: "encode",
    done: 0,
    speed: null,
    left: null,
    outcome: null,
    trouble: null,
    ...rest,
  };
}

const photo = { w: 4032, h: 3024, codec: "jpeg" };
const film = { w: 3840, h: 2160, codec: "h264", fps: 29.97, kbps: 48000 };

function files(scene: Scene): Item[] {
  if (scene === "empty" || scene === "welcome") return [];
  if (scene === "many") {
    return Array.from({ length: 5200 }, (_, n) => {
      const v = n % 9 === 4;
      const mb = v ? 40 + ((n * 37) % 400) : 2 + ((n * 13) % 70) / 10;
      return item(v ? `VID_${String(n).padStart(4, "0")}.mp4` : `IMG_${String(n).padStart(4, "0")}.jpg`, v ? "video" : "image", mb, mb * (0.2 + ((n * 7) % 40) / 100), { facts: v ? { ...film, seconds: 20 + (n % 200) } : photo });
    });
  }
  const list = [
    item("IMG_2041.jpg", "image", 5.84, 1.62, { facts: photo }),
    item("Gün batımı.heic", "image", 2.91, 1.18, { facts: { ...photo, codec: "heic" }, overrides: { imageFormat: "jpeg" } }),
    item("Kayak dersi.mp4", "video", 486, 71, { facts: { ...film, seconds: 83.4 }, overrides: { trim: { start: 4, end: 71, total: 83.4 }, videoEdge: 1920 } }),
    item("Doğum günü.mov", "video", 1240, 164, { facts: { ...film, codec: "hevc", seconds: 192, hdr: true, fps: 60 } }),
    item("Ekran görüntüsü 2026-11-04.png", "image", 3.4, 0.61, { facts: { w: 2560, h: 1440, codec: "png" } }),
    item("Röportaj kaydı.wav", "audio", 318, 28.4, { facts: { seconds: 1804, codec: "pcm_s16le", kbps: 1411 } }),
    item("logo.webp", "image", 0.08, 0.08, { facts: { w: 512, h: 512, codec: "webp" } }),
    item("Panorama.jpg", "image", 14.2, 3.9, { facts: { w: 12000, h: 3200, codec: "jpeg" } }),
    item("komik.gif", "video", 9.7, 0.74, { facts: { w: 480, h: 270, seconds: 6.2, codec: "gif", fps: 15, sounds: 0 } }),
    item("IMG_2042.jpg", "image", 6.1, null, { facts: photo, guessing: true }),
  ];
  const done = (n: number, to: number, how: string, more: Partial<Item> = {}) => {
    const i = list[n];
    Object.assign(i, { status: "done", guess: null, outcome: { path: `C:\\Users\\Deniz\\Desktop\\sıkıştırılmış\\${i.name}`, bytes: Math.round(to * MB), w: i.facts?.w ?? 0, h: i.facts?.h ?? 0, score: 78, how, notes: [], took: i.kind === "video" ? 21 : 0.6 } }, more);
  };
  if (scene === "run" || scene === "paused") {
    done(0, 1.58, "jpeg");
    done(1, 1.2, "jpeg");
    Object.assign(list[2], { status: "working", done: 0.63, speed: 6.4, left: 4 });
    Object.assign(list[3], { status: "working", phase: "look", done: 0.12 });
    done(4, 0.58, "png");
    Object.assign(list[6], { status: "kept", outcome: { path: list[6].path, bytes: list[6].bytes, w: 512, h: 512, score: null, how: "copy", notes: [], took: 0 } });
  }
  if (scene === "done" || scene === "partly") {
    [1.58, 1.2, 69.8, 158, 0.58, 27.9, 0.08, 3.7, 0.71, 1.66].forEach((to, n) => done(n, to, ["jpeg", "jpeg", "hevc nvenc", "hevc nvenc", "png", "aac", "webp", "jpeg", "h264 nvenc", "jpeg"][n], { guessing: false }));
    Object.assign(list[6], { status: "kept" });
    list[2].outcome!.w = 1920;
    list[2].outcome!.h = 1080;
  }
  if (scene === "partly") {
    Object.assign(list[4], { status: "failed", outcome: null, trouble: { key: "damaged", detail: "" } });
    Object.assign(list[7], { status: "failed", outcome: null, trouble: { key: "no_access", detail: "" } });
  }
  return list;
}

export const UPDATE_SCENES = ["none", "offer", "downloading", "ready", "failed", "installing", "updated", "mandatory"] as const;
export type UpdateScene = (typeof UPDATE_SCENES)[number];

/** Made-up notes in the server's "version\nnote" block form (2.0.0 is the running one: left out). */
const NOTES = ["2.0.2", "- Karşılaştırma ekranı daha hızlı açılıyor.", "- AVIF fotoğraflar biraz daha küçük.", "", "2.0.1", "- Çok uzun videolarda tahmin daha isabetli.", "", "2.0.0", "- Yeni tasarım."].join("\n");

/** The update status of a scene; `busy` = files are being made smaller (what a downloaded update then waits for). */
export function updateState(scene: UpdateScene, busy: boolean): UpdateStatus {
  const u: UpdateStatus = { current: "2.0.0", offer: { version: "2.0.2", notes: NOTES, size: 24 * MB, mandatory: scene === "mandatory" }, phase: { state: "idle" }, done: 0, total: 0, waitingFor: "", updatedFrom: "", dev: false };
  if (scene === "none") u.offer = null;
  if (scene === "updated") Object.assign(u, { offer: null, current: "2.0.2", updatedFrom: "2.0.0" });
  if (scene === "downloading") Object.assign(u, { phase: { state: "downloading" }, done: 9 * MB, total: 24 * MB, waitingFor: busy ? "session" : "" });
  if (scene === "ready") Object.assign(u, { phase: { state: "ready" }, waitingFor: busy ? "session" : "window" });
  if (scene === "installing") u.phase = { state: "installing" };
  if (scene === "failed") u.phase = { state: "failed", error: "checksum" };
  return u;
}

export function createMock(search: string): Backend {
  const q = new URLSearchParams(search);
  const scene = (q.get("scene") as Scene) ?? "list";
  const items = files(scene);
  const saved = q.get("saved") === "0" ? { bytes: 0, files: 0 } : { bytes: 38.4 * 1024 * MB, files: 2316 };
  const app: AppView = {
    rev: 1,
    version: q.get("version") ?? "2.0.0",
    lang: (q.get("lang") as "tr" | "en") ?? "tr",
    settings: settings(q),
    profile: q.get("profile") ?? "balanced",
    presets: q.get("own") !== null ? [{ id: "own-1", name: "Tatil videoları" }, { id: "own-2", name: "Blog" }] : [],
    autostart: false,
    shellMenu: true,
    output: "C:\\Users\\Deniz\\Desktop\\sıkıştırılmış",
    suffix: "_küçük",
    ffmpeg: scene === "noffmpeg" ? { state: "missing" } : scene === "loading" ? { state: "loading", done: 0.42 } : { state: "found", path: "C:\\Users\\Deniz\\AppData\\Local\\MediaCompressor\\ffmpeg\\ffmpeg.exe" },
    hardware: { works: ["nvenc", "qsv", "cpu"], auto: "nvenc", cards: [{ name: "NVIDIA GeForce RTX 3060", family: "nvenc" }, { name: "Intel UHD Graphics 770", family: "qsv" }] },
    after: "nothing",
    watch: { taken: 12, missing: false },
    saved,
    notice: q.get("notice") !== null ? { id: "n1", text: "Yeni sürümde yakınlaştırma daha hızlı.", url: "https://macik.com.tr", level: "info" } : null,
    media: "/mock-media",
    dataDir: "C:\\Users\\Deniz\\AppData\\Roaming\\MediaCompressor",
  };
  const sum = (over: Partial<Summary> = {}): Summary => {
    const of = (s: Item["status"]) => items.filter((i) => i.status === s);
    const out = [...of("done"), ...of("kept")];
    return { files: items.length, done: of("done").length, kept: of("kept").length, skipped: 0, failed: of("failed").length, stopped: 0, before: out.reduce((n, i) => n + i.bytes, 0), after: out.reduce((n, i) => n + i.outcome!.bytes, 0), took: 74, folder: app.output, ended: false, ...over };
  };
  const running = scene === "run" || scene === "paused";
  let run = running ? { paused: scene === "paused", stopping: false, done: 0.46, left: 38, took: 31, soFar: sum() } : null;
  let last: Summary | null = scene === "done" || scene === "partly" ? sum() : null;
  // the bar of a finished run is shown when the window sees it end
  let first = last !== null;
  const changes = (): Changes => {
    const waiting = items.filter((i) => i.status === "waiting");
    const c: Changes = {
      rev: Date.now(),
      full: true,
      items: [...items],
      gone: [],
      totals: { files: items.length, waiting: waiting.length, bytes: items.reduce((n, i) => n + i.bytes, 0), waitingBytes: waiting.reduce((n, i) => n + i.bytes, 0), guess: waiting.some((i) => i.guess) ? waiting.reduce((n, i) => n + (i.guess?.bytes ?? i.bytes * 0.3), 0) : null, guessing: waiting.some((i) => i.guessing) },
      run: first ? { paused: false, stopping: false, done: 1, left: 0, took: 74, soFar: sum() } : run,
      last: first ? null : last,
      adding: false,
    };
    if (first) {
      first = false;
      setTimeout(() => queueCb(2), 60);
    }
    return c;
  };
  let queueCb: (rev: number) => void = () => {};
  let stateCb: (s: AppView) => void = () => {};
  const push = () => stateCb({ ...app, rev: ++app.rev });
  const scenes = UPDATE_SCENES as readonly string[];
  const wanted = q.get("update") ?? (q.get("offer") ? "offer" : "none");
  let update = updateState(scenes.includes(wanted) ? (wanted as UpdateScene) : "none", q.get("busy") === "1");
  const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
  const factor = (f: string, level: string) => ({ original: 0.28, jpeg: 0.28, webp: 0.22, avif: 0.155, jxl: 0.18, png: 0.9 })[f]! * ({ small: 0.62, balanced: 1, max: 2.1 }[level] ?? 1);

  const answer = async (cmd: string, a: Record<string, unknown>): Promise<unknown> => {
    const ids = (a.ids as number[]) ?? [];
    switch (cmd) {
      case "get_state":
        return { ...app, settings: { ...app.settings } };
      case "queue":
        return changes();
      case "set_settings":
        Object.assign(app.settings, a.values);
        if (Object.keys(a.values as object).some((k) => ["codec", "quality_level", "quality_mode", "image_format", "video_res"].includes(k))) app.profile = "custom";
        return null;
      case "apply_preset":
        app.profile = a.id as string;
        return null;
      case "save_preset":
        app.presets.push({ id: `own-${app.presets.length + 1}`, name: a.name as string });
        app.profile = app.presets.at(-1)!.id;
        return app.profile;
      case "delete_preset":
        app.presets = app.presets.filter((p) => p.id !== a.id);
        return push();
      case "set_overrides":
        for (const i of items.filter((x) => ids.includes(x.id))) {
          const o: Record<string, unknown> = { ...i.overrides };
          for (const [k, v] of Object.entries(a.change as object)) v === "unset" ? delete o[k] : (o[k] = v);
          i.overrides = Object.keys(o).length ? (o as Overrides) : null;
          items[items.indexOf(i)] = { ...i };
        }
        return queueCb(1);
      case "remove":
        for (const id of ids) items.splice(items.findIndex((i) => i.id === id), 1);
        return queueCb(1);
      case "clear":
        items.splice(0, items.length, ...(a.finished ? items.filter((i) => i.status === "waiting") : []));
        last = null;
        return queueCb(1);
      case "start":
        if (app.ffmpeg.state !== "found" && !a.withoutFilms) throw "needs_ffmpeg";
        run = { paused: false, stopping: false, done: 0.02, left: 80, took: 0, soFar: sum() };
        queueCb(1);
        return items.length;
      case "pause":
        if (run) run = { ...run, paused: a.on as boolean };
        return queueCb(1);
      case "stop":
        run = null;
        return queueCb(1);
      case "set_after":
        app.after = a.what as AppView["after"];
        return null;
      case "copy_results":
        return ids.length;
      case "can_replace":
        return q.get("bin") !== "no";
      case "compare_image": {
        await wait(q.get("slow") !== null ? 60_000 : 250);
        const i = items.find((x) => x.id === a.id)!;
        const c = a.change as Partial<Settings>;
        return { before: `/mock-media/side/${i.id}-before`, after: `/mock-media/side/${i.id}-after`, beforeBytes: i.bytes, afterBytes: i.bytes * factor(c.image_format ?? "original", c.quality_level ?? "balanced"), beforeSize: [4032, 3024], afterSize: [4032, 3024], ext: "jpg", score: c.quality_level === "small" ? 63 : c.quality_level === "max" ? 88 : 76, quality: 71, kept: false } satisfies ImageSides;
      }
      case "compare_size": {
        await wait(150);
        const i = items.find((x) => x.id === a.id)!;
        const c = a.change as Partial<Settings>;
        return { bytes: i.bytes * factor(c.image_format!, c.quality_level ?? "balanced"), ext: "", score: 76 };
      }
      case "compare_film": {
        await wait(400);
        const i = items.find((x) => x.id === a.id)!;
        const c = a.change as Partial<Settings>;
        return { before: `/mock-media/side/film-before.webm`, after: `/mock-media/side/film-after.webm`, beforeBytes: i.bytes, afterBytes: i.bytes * ({ h264: 0.21, hevc: 0.14, av1: 0.11 }[c.codec ?? "hevc"]) * ({ small: 0.6, balanced: 1, max: 2 }[c.quality_level ?? "balanced"]), start: (a.at as number | null) ?? 31, seconds: 4, score: 71, encoder: "hevc_nvenc" } satisfies FilmSides;
      }
      case "get_update":
        return update;
      case "check_update_now":
        return update.offer ? `offer:${update.offer.version}` : "up_to_date";
      case "start_update":
        if (!update.offer) throw "no_offer";
        return void (update = updateState("downloading", false));
      case "install_update_now":
        if (update.phase.state !== "ready") return false;
        update = updateState("installing", false);
        return true;
      case "decline_update":
        return update.offer !== null;
      case "notice_state": {
        const toast: Toast = { seq: 1, kind: "success", key: "run_done", arg: ["48", String(312 * MB), "0", String(402 * MB)].join("\u0001"), action: "folder", path: app.output, ms: 600_000 };
        return { toast, theme: app.settings.theme, style: app.settings.design, lang: app.settings.language, accent: app.settings.accent };
      }
      case "tray_menu_state":
        return menuStateFrom(app, q.get("window") !== "hidden", update.offer?.version ?? null, running ? 46 : null);
      default:
        return null;
    }
  };
  const off = async () => () => {};
  return {
    call: (cmd, args) => answer(cmd, (args ?? {}) as Record<string, unknown>),
    onState: async (cb) => ((stateCb = cb), () => {}),
    onQueue: async (cb) => ((queueCb = cb), () => {}),
    onDrag: off,
    onUpdate: off,
    onOpenUpdate: off,
    onOpenSettings: off,
    onNotify: async (cb) => {
      const k = q.get("toast");
      if (k) setTimeout(() => cb({ seq: 1, kind: (q.get("kind") as Toast["kind"]) ?? "info", key: k, arg: q.get("arg") ?? "", action: "", path: "", ms: 600_000 }), 200);
      return () => {};
    },
    onNotice: off,
    onMenu: off,
  };
}
