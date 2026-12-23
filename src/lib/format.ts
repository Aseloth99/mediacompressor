/**
 * Numbers, sizes and times for the UI (pure; tested with node --test). Turkish writes "1,2 GB" and "%45", English
 * "1.2 GB" and "45%".
 */
import type { Lang } from "./i18n";

const local = (s: string, lang: Lang): string => (lang === "tr" ? s.replace(".", ",") : s);

/** The percent sign around a number that is already written out. */
export function pctText(value: number | string, lang: Lang): string {
  return lang === "tr" ? `%${value}` : `${value}%`;
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** "800 B", "512 KB", "10,4 MB", "1,25 GB": three digits at most, no needless zeros after big numbers. */
export function size(bytes: number, lang: Lang): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  let n = bytes;
  let unit = 0;
  // 1023.9 KB must not become "1024 KB"
  while (n >= 999.5 && unit < UNITS.length - 1) {
    n /= 1024;
    unit++;
  }
  const digits = unit < 2 ? 0 : n < 10 ? 2 : n < 100 ? 1 : 0;
  return `${local(n.toFixed(digits), lang)} ${UNITS[unit]}`;
}

/** "84,2 MB/sn" / "84.2 MB/s". */
export function rate(bytesPerSecond: number, lang: Lang): string {
  return `${size(Math.max(0, bytesPerSecond), lang)}/${lang === "tr" ? "sn" : "s"}`;
}

/** "8 sn", "2 dk 15 sn", "1 sa 3 dk", "2 gün": at most two units. */
export function duration(seconds: number, lang: Lang): string {
  const s = Math.max(0, Math.round(seconds));
  const u = lang === "tr" ? { s: "sn", m: "dk", h: "sa", d: "gün" } : { s: "s", m: "min", h: "h", d: "d" };
  if (s < 60) return `${s} ${u.s}`;
  if (s < 3600) return `${Math.floor(s / 60)} ${u.m}${s % 60 && s < 600 ? ` ${s % 60} ${u.s}` : ""}`;
  if (s < 86400) return `${Math.floor(s / 3600)} ${u.h}${Math.floor((s % 3600) / 60) ? ` ${Math.floor((s % 3600) / 60)} ${u.m}` : ""}`;
  return `${Math.floor(s / 86400)} ${u.d}`;
}

/** The length of a film as a clock: "0:07", "12:45", "1:02:03"; `tenths` adds ".4" the way the language writes it (the trim window). */
export function clock(seconds: number, tenths: Lang | false = false): string {
  const all = Math.max(0, tenths ? Math.round(seconds * 10) / 10 : Math.round(seconds));
  const s = Math.floor(all);
  const [h, m] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60)];
  const two = (n: number) => String(n).padStart(2, "0");
  return (h ? `${h}:${two(m)}` : String(m)) + `:${two(s % 60)}` + (tenths ? `${tenths === "tr" ? "," : "."}${Math.round((all - s) * 10)}` : "");
}

/** "1:02.5", "62,5" or "1:00:03" -> seconds; null when it is no time. */
export function parseClock(text: string): number | null {
  const parts = text.trim().replace(",", ".").split(":");
  if (!parts.length || parts.length > 3 || !parts.every((p, i) => (i === parts.length - 1 ? /^\d+(\.\d+)?$/ : /^\d+$/).test(p))) return null;
  return parts.reduce((sum, p) => sum * 60 + Number(p), 0);
}

/** Whole percent of 0…1, never 100 before the end. */
export function percent(done: number): number {
  return done >= 1 ? 100 : Math.max(0, Math.min(99, Math.floor(done * 100)));
}

/** By how much `after` is smaller than `before`, whole percent (0 when it is not). */
export function percentSaved(before: number, after: number): number {
  if (!(before > 0) || after >= before) return 0;
  // 99.6 % of a big film is not "all of it"
  return Math.min(99, Math.max(after < before ? 1 : 0, Math.round((1 - after / before) * 100)));
}

/** "1920 × 1080" */
export const pixels = (w: number, h: number): string => (w && h ? `${w} × ${h}` : "");

/** A number with at most `digits` decimals in the language's way: "29,97", "30". */
export function number(n: number, lang: Lang, digits = 2): string {
  return local(String(Number(n.toFixed(digits))), lang);
}

/** The last part of a path ("C:\\a\\b.json" → "b.json"). */
export function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** The end of a long path, so that the folder's own name stays in sight: "…\\Fotoğraflar\\Tatil". */
export function shortPath(path: string, max = 38): string {
  if (path.length <= max) return path;
  const parts = path.split(/[\\/]/).filter(Boolean);
  let out = parts.pop() ?? "";
  while (parts.length && out.length + parts[parts.length - 1].length + 3 <= max) out = `${parts.pop()}\\${out}`;
  return `…\\${out}`;
}
