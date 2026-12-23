/**
 * Pure rules of the list: what arrived is merged in, what is shown and in which order, what a row says (tested with
 * node --test).
 */
import type { Changes, Facts, Item, Kind, Level, Overrides, Summary } from "./api";
import { fill, isKey, t, type Key, type Lang } from "./i18n";
import { clock, duration, number, percent, percentSaved, pctText, pixels } from "./format";

/** The list after the changes; rows that did not change stay the same objects (the page draws only the others). */
export function merge(items: readonly Item[], c: Pick<Changes, "full" | "items" | "gone">): Item[] {
  if (c.full) return c.items;
  if (!c.items.length && !c.gone.length) return items as Item[];
  const gone = new Set(c.gone);
  const fresh = new Map(c.items.map((i) => [i.id, i]));
  const out: Item[] = [];
  for (const i of items) {
    if (gone.has(i.id)) continue;
    const n = fresh.get(i.id);
    if (n) fresh.delete(i.id);
    out.push(n ?? i);
  }
  return out.concat([...fresh.values()].filter((i) => !gone.has(i.id)));
}

// ---------------------------------------------------------------- what is shown

export type Filter = "all" | Kind | "trouble";
export const SORTS = ["added", "name", "size", "saving"] as const;
export type Sort = (typeof SORTS)[number];

export const hasTrouble = (i: Item): boolean => i.status === "failed" || (i.status === "waiting" && i.trouble !== null);

export function counts(items: readonly Item[]): Record<Filter, number> {
  const n: Record<Filter, number> = { all: items.length, image: 0, video: 0, audio: 0, trouble: 0 };
  for (const i of items) {
    n[i.kind]++;
    if (hasTrouble(i)) n.trouble++;
  }
  return n;
}

export function shown(items: readonly Item[], filter: Filter, sort: Sort, search: string): Item[] {
  const words = search.toLocaleLowerCase("tr").split(/\s+/).filter(Boolean);
  let out = items.filter((i) => {
    if (filter === "trouble" ? !hasTrouble(i) : filter !== "all" && i.kind !== filter) return false;
    if (!words.length) return true;
    const text = i.path.toLocaleLowerCase("tr");
    return words.every((w) => text.includes(w));
  });
  if (sort === "name") {
    const by = new Intl.Collator("tr", { numeric: true, sensitivity: "base" });
    out = out.toSorted((a, b) => by.compare(a.name, b.name));
  } else if (sort === "size") out = out.toSorted((a, b) => b.bytes - a.bytes);
  else if (sort === "saving") out = out.toSorted((a, b) => won(b) - won(a));
  return out;
}

/** The part of a long list that is on screen: the first row and the one after the last. */
export function onScreen(total: number, top: number, height: number, row: number, extra = 6): [number, number] {
  const from = Math.max(0, Math.floor(top / row) - extra);
  return [Math.min(from, total), Math.min(total, Math.ceil((top + height) / row) + extra)];
}

/** The photos and the films among these files. */
export function photosOf(items: readonly Item[], ids: readonly number[]): { photos: number[]; films: number[] } {
  const of = (k: Kind) => items.filter((i) => i.kind === k && ids.includes(i.id)).map((i) => i.id);
  return { photos: of("image"), films: of("video") };
}

/** The ids a click selects: only this one, this one too (Ctrl), or everything up to this one (Shift). */
export function select(ids: readonly number[], now: ReadonlySet<number>, anchor: number | null, id: number, how: "only" | "too" | "upto"): Set<number> {
  if (how === "too") {
    const n = new Set(now);
    if (!n.delete(id)) n.add(id);
    return n;
  }
  const [from, to] = [anchor === null ? -1 : ids.indexOf(anchor), ids.indexOf(id)];
  if (how === "upto" && from >= 0 && to >= 0) return new Set(ids.slice(Math.min(from, to), Math.max(from, to) + 1));
  return new Set([id]);
}

// ---------------------------------------------------------------- sizes

export interface Result {
  bytes: number;
  /** Whole percent saved. */
  saved: number;
  /** It is written; otherwise an estimate. */
  sure: boolean;
}

export function resultOf(i: Item): Result | null {
  if (i.outcome && (i.status === "done" || i.status === "kept" || i.status === "skipped")) return { bytes: i.outcome.bytes, saved: percentSaved(i.bytes, i.outcome.bytes), sure: true };
  if (i.guess && (i.status === "waiting" || i.status === "working")) return i.guess.keep ? { bytes: i.bytes, saved: 0, sure: false } : { bytes: i.guess.bytes, saved: percentSaved(i.bytes, i.guess.bytes), sure: false };
  return null;
}
const won = (i: Item): number => {
  const r = resultOf(i);
  return r ? i.bytes - r.bytes : -1;
};

// ---------------------------------------------------------------- words

const CODECS: Record<string, string> = {
  h264: "H.264", hevc: "HEVC", av1: "AV1", vp9: "VP9", vp8: "VP8", mpeg4: "MPEG-4", mpeg2video: "MPEG-2", mpeg1video: "MPEG-1", prores: "ProRes", mjpeg: "MJPEG", wmv3: "WMV", vc1: "VC-1", gif: "GIF", dvvideo: "DV",
  aac: "AAC", mp3: "MP3", opus: "Opus", vorbis: "Vorbis", flac: "FLAC", alac: "ALAC", ac3: "AC-3", eac3: "E-AC-3", dts: "DTS", wmav2: "WMA", pcm_s16le: "PCM", pcm_s24le: "PCM",
};
export const codecName = (c: string): string => CODECS[c] ?? c.toUpperCase();

/** "4032 × 3024", "1920 × 1080 · 2:31 · H.264 · 30 fps", "3:12 · MP3 · 320 kbps": what the file is. */
export function factsText(i: Item, lang: Lang): string {
  const f: Facts | null = i.facts;
  const type = i.ext.toUpperCase();
  if (!f) return type;
  if (f.offline) return `${type} · ${t(lang, "factOffline")}`;
  const parts: string[] = [];
  if (i.kind === "image") parts.push(pixels(f.w, f.h), type);
  else if (i.kind === "video") {
    parts.push(pixels(f.w, f.h), f.seconds ? clock(f.seconds) : "", codecName(f.codec), f.fps ? `${number(f.fps, lang)} fps` : "");
    if (!f.sounds && i.ext !== "gif") parts.push(t(lang, "factSilent"));
  } else parts.push(f.seconds ? clock(f.seconds) : "", codecName(f.codec), f.kbps ? `${Math.round(f.kbps)} kbps` : "");
  if (f.hdr) parts.push("HDR");
  return parts.filter(Boolean).join(" · ");
}

const LEVEL: Record<Level, Key> = { small: "levelSmall", balanced: "levelBalanced", max: "levelMax" };
const FORMATS: Record<string, string> = { jpeg: "JPEG", webp: "WebP", avif: "AVIF", jxl: "JPEG XL", png: "PNG", gif: "GIF" };
export const formatName = (f: string): string => FORMATS[f] ?? f.toUpperCase();

/** What is different for this one file, as short words. */
export function exceptions(o: Overrides | null, lang: Lang): string[] {
  if (!o) return [];
  const out: string[] = [];
  if (o.trim) out.push(`${clock(o.trim.start)} – ${clock(o.trim.end)}`);
  if (o.make && o.make !== "video") out.push(fill(t(lang, "tagMake"), { what: o.make === "audio" ? t(lang, "makeAudioShort") : formatName(o.make) }));
  if (o.make === "video") out.push(fill(t(lang, "tagMake"), { what: "Video" }));
  if (o.level) out.push(t(lang, LEVEL[o.level]));
  if (o.imageFormat) out.push(o.imageFormat === "original" ? t(lang, "sameFormat") : formatName(o.imageFormat));
  for (const edge of [o.videoEdge, o.imageEdge]) if (edge !== undefined) out.push(edge === null ? t(lang, "sameSize") : edgeName(edge));
  if (o.fps !== undefined) out.push(o.fps === null ? t(lang, "sameFps") : `${number(o.fps, lang)} fps`);
  if (o.removeAudio !== undefined) out.push(t(lang, o.removeAudio ? "tagSilent" : "tagSound"));
  return out;
}

const EDGES: [number, string][] = [[3840, "4K"], [2560, "1440p"], [1920, "1080p"], [1280, "720p"], [854, "480p"]];
export const edgeName = (px: number): string => EDGES.find(([e]) => e === px)?.[1] ?? `${px} px`;

export interface RowState {
  text: string;
  tone: "" | "ok" | "warn" | "bad" | "accent";
}

/** The second line of a row while or after something happened to it; "" = the file's facts are shown. */
export function stateText(i: Item, lang: Lang): RowState {
  const say = (key: Key, vars: Record<string, string | number> = {}) => fill(t(lang, key), vars);
  const trouble = () => troubleText(lang, i.trouble ? `${i.trouble.key}|${i.trouble.detail}` : "failed");
  switch (i.status) {
    case "working": {
      const parts = [say(i.phase === "look" ? "stLook" : i.phase === "again" ? "stAgain" : "stWorking")];
      if (i.done > 0) parts.push(pctText(percent(i.done), lang));
      if (i.left !== null && i.left >= 1) parts.push(say("timeLeft", { t: duration(i.left, lang) }));
      if (i.speed) parts.push(`${number(i.speed, lang, 1)}×`);
      return { text: parts.join(" · "), tone: "accent" };
    }
    case "done": {
      const o = i.outcome;
      const parts = [say("stDone")];
      if (o) {
        if (o.w && o.h) parts.push(pixels(o.w, o.h));
        if (o.how) parts.push(howText(o.how, lang));
        if (o.took >= 1) parts.push(duration(o.took, lang));
      }
      return { text: parts.join(" · "), tone: "ok" };
    }
    case "kept":
      return { text: say("stKept"), tone: "" };
    case "skipped":
      return { text: say("stSkipped"), tone: "" };
    case "stopped":
      return { text: say("stStopped"), tone: "warn" };
    case "failed":
      return { text: trouble(), tone: "bad" };
    default:
      return i.trouble ? { text: trouble(), tone: "warn" } : { text: "", tone: "" };
  }
}

/** What the engine could not do ("key" or "key|detail"), in words. */
export function troubleText(lang: Lang, said: string): string {
  const [key, ...detail] = said.split("|");
  const arg = detail.join("|");
  const k = isKey(`tr_${key}`) ? (`tr_${key}` as Key) : isKey(key) ? key : null;
  return (k ? fill(t(lang, k), { arg }) : fill(t(lang, "tr_failed"), { arg: said })).replace(/ ?\(\)/, "");
}

const FAMILY: Record<string, string> = { nvenc: "NVENC", amf: "AMF", qsv: "Quick Sync", cpu: "" };

/** "hevc nvenc" -> "HEVC (NVENC)", "avif" -> "AVIF", "copy" -> its own words. */
export function howText(how: string, lang: Lang): string {
  if (how === "copy") return t(lang, "howCopy");
  const [codec, family = ""] = how.split(" ");
  const name = FORMATS[codec] ?? codecName(codec);
  return FAMILY[family] ? `${name} (${FAMILY[family]})` : name;
}

/** What a measured score means to the eye: of a photo (SSIMULACRA 2) or a film (the app's own scale). */
export function scoreKey(score: number, film: boolean): Key {
  const [best, good, fair] = film ? [80, 62, 48] : [85, 72, 58];
  return score >= best ? "scoreBest" : score >= good ? "scoreGood" : score >= fair ? "scoreFair" : "scoreLow";
}

/** The bar of a finished run: "48 dosya", what was saved and whether something went wrong. */
export function runWords(s: Summary, lang: Lang): { title: string; tone: "ok" | "warn" | "bad" | "" } {
  const n = s.done + s.kept;
  const title = fill(t(lang, s.ended ? "runStopped" : n ? "runDone" : s.failed ? "runFailed" : "runNothing"), { n, all: s.files });
  return { title, tone: s.failed ? (n ? "warn" : "bad") : s.ended ? "warn" : n ? "ok" : "" };
}
