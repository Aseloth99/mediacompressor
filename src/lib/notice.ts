import { fill, isKey, t, type Lang } from "./i18n";
import { duration, percentSaved, pctText, size } from "./format";

/**
 * A notice's text in `lang`. What a run did comes as "done\u0001saved\u0001failed\u0001before" (commands.rs `ended`);
 * a command's error may carry its reason ("key|reason", Windows' own words); everything else has a plain argument.
 */
export function notice(lang: Lang, key: string, arg = ""): string {
  const at = key.indexOf("|");
  if (at > 0 && isKey(key.slice(0, at))) return fill(t(lang, key.slice(0, at) as never), { arg: key.slice(at + 1) });
  if (!isKey(key)) return key;
  if (!arg.includes("\u0001")) return fill(t(lang, key), { arg });
  const [done, saved, failed, before] = arg.split("\u0001").map(Number);
  const saves = saved > 0 ? fill(t(lang, "noticeSaved"), { size: size(saved, lang), pct: pctText(percentSaved(before, before - saved), lang) }) : t(lang, "noticeNothing");
  return fill(t(lang, key), { n: done, failed, saves });
}

/** How long something took, for a sentence. */
export const tookText = (seconds: number, lang: Lang): string => duration(seconds, lang);
