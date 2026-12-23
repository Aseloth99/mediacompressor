/** The lists of the drop-downs (pure; tested with node --test). */
import type { Choice } from "./Select.svelte";
import type { Settings } from "./api";
import { t, type Key, type Lang } from "./i18n";
import { baseName, number, pctText } from "./format";
import { edgeName, formatName } from "./queue";

export const BUILT_IN = ["balanced", "fast", "quality", "whatsapp", "email", "discord", "instagram", "web", "archive"] as const;
export type BuiltIn = (typeof BUILT_IN)[number];
export const PRESET_ICON: Record<BuiltIn, string> = { balanced: "scale", fast: "bolt", quality: "sparkle", whatsapp: "chat", email: "mail", discord: "gamepad", instagram: "camera", web: "globe", archive: "archive" };

export const presetName = (id: string, own: readonly { id: string; name: string }[], lang: Lang): string =>
  (BUILT_IN as readonly string[]).includes(id) ? t(lang, `pr_${id}` as Key) : (own.find((p) => p.id === id)?.name ?? t(lang, "pr_custom"));

/** "Orijinal", "1080p" and "1284px" are config.json's words; null = as it is. */
const NAMED: Record<string, number> = { "2160p": 3840, "1440p": 2560, "1080p": 1920, "720p": 1280, "480p": 854 };
export function edgeOf(res: string): number | null {
  if (NAMED[res]) return NAMED[res];
  const n = Number(/^(\d+)px$/.exec(res)?.[1]);
  return Number.isFinite(n) && n > 0 ? n : null;
}
export function resOf(edge: number | null, film: boolean): string {
  if (edge === null) return "Orijinal";
  const named = film ? Object.keys(NAMED).find((k) => NAMED[k] === edge) : undefined;
  return named ?? `${edge}px`;
}
export const FILM_EDGES = [3840, 2560, 1920, 1280, 854];
export const PHOTO_EDGES = [3840, 2560, 2048, 1920, 1600, 1280, 1080];
export const CUSTOM = -1;

/** The sizes of a film or a photo, with the one in use even when it is not on the list, and "Özel…" at the end. */
export function edgeChoices(now: number | null, film: boolean, lang: Lang): Choice<number | null>[] {
  const list = film ? FILM_EDGES : PHOTO_EDGES;
  const all = now !== null && !list.includes(now) ? [...list, now].sort((a, b) => b - a) : list;
  return [
    { value: null, label: t(lang, "sameSize") },
    ...all.map((e) => ({ value: e, label: film ? edgeName(e) : `${e} px` })),
    { value: CUSTOM, label: t(lang, "customSize") },
  ];
}

export const FPS = [60, 50, 30, 25, 24, 15];
export function fpsChoices(now: number | null, lang: Lang): Choice<number | null>[] {
  const all = now !== null && !FPS.includes(now) ? [...FPS, now].sort((a, b) => b - a) : FPS;
  return [{ value: null, label: t(lang, "sameFps") }, ...all.map((f) => ({ value: f, label: `${number(f, lang)} fps` }))];
}

/** "128k" with a unit: "128 kbps", "2,5 Mbps". */
export function bitrateName(b: string, lang: Lang): string {
  const k = Number(/^(\d+)k$/.exec(b)?.[1]);
  if (!k) return b === "auto" ? t(lang, "auto") : b;
  return k >= 1000 ? `${number(k / 1000, lang, 1)} Mbps` : `${k} kbps`;
}
export const SOUND_RATES = ["320k", "256k", "192k", "160k", "128k", "96k", "64k"];
export const FILM_RATES = ["40000k", "20000k", "12000k", "8000k", "5000k", "2500k", "1200k", "600k"];
export function rateChoices(now: string, film: boolean, lang: Lang): Choice<string>[] {
  const list = film ? ["auto", ...FILM_RATES] : SOUND_RATES;
  const kbps = (b: string) => (b === "auto" ? Infinity : parseInt(b, 10));
  const all = list.includes(now) ? list : [...list, now].sort((a, b) => kbps(b) - kbps(a));
  return all.map((b) => ({ value: b, label: b === "auto" ? t(lang, "bitrateAuto") : bitrateName(b, lang) }));
}

export const LIMITS: Record<string, string> = { discord: "10 MB", email: "20 MB", whatsapp: "64 MB" };
/** "7.5mb" -> "7,5 MB" */
export function limitName(v: string, lang: Lang): string {
  if (v === "off") return t(lang, "limitOff");
  if (LIMITS[v]) return LIMITS[v];
  const mb = parseFloat(v);
  return mb < 1 ? `${number(mb * 1000, lang)} KB` : `${number(mb, lang)} MB`;
}
/** What was typed as a size -> config.json's word; null when it is none ("7,5", "500 kb", "25MB"). */
export function parseLimit(text: string): string | null {
  const m = /^(\d+(?:[.,]\d+)?)\s*(kb|k|mb|m)?$/i.exec(text.trim());
  if (!m) return null;
  const n = Number(m[1].replace(",", ".")) / (/^k/i.test(m[2] ?? "") ? 1000 : 1);
  return n >= 0.02 && n <= 100_000 ? `${Number(n.toFixed(3))}mb` : null;
}

const LEVEL: Record<Settings["quality_level"], Key> = { small: "levelSmall", balanced: "levelBalanced", max: "levelMax" };
const CODEC: Record<Settings["codec"], string> = { h264: "H.264", hevc: "HEVC", av1: "AV1" };

/** What the closed parts of the settings column say. */
export function sums(s: Settings, lang: Lang, folder = ""): Record<"quality" | "film" | "photo" | "sound" | "limit" | "output", string> {
  const film = [CODEC[s.codec], s.video_res === "Orijinal" ? t(lang, "sameSizeShort") : edgeName(edgeOf(s.video_res) ?? 0)];
  if (s.fps) film.push(`${number(s.fps, lang)} fps`);
  if (s.remove_audio) film.push(t(lang, "tagSilent"));
  const edge = edgeOf(s.image_res);
  return {
    quality: s.quality_mode === "smart" ? t(lang, LEVEL[s.quality_level]) : `CRF ${s.crf} · ${s.image_quality_auto ? t(lang, "auto") : pctText(s.image_quality, lang)}`,
    film: film.join(" · "),
    photo: [s.image_format === "original" ? t(lang, "sameFormatShort") : formatName(s.image_format), edge === null ? t(lang, "sameSizeShort") : `${edge} px`].join(" · "),
    sound: [s.audio_format === "original" ? t(lang, "sameFormatShort") : s.audio_format === "aac" ? "AAC" : s.audio_format === "mp3" ? "MP3" : "Opus", bitrateName(s.audio_bitrate, lang)].join(" · "),
    limit: limitName(s.target_size, lang),
    output: s.output_mode === "folder" && folder ? baseName(folder) : t(lang, s.output_mode === "folder" ? "outFolder" : s.output_mode === "beside" ? "outBeside" : "outReplace"),
  };
}
