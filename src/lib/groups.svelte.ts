import { SvelteSet } from "svelte/reactivity";

/** Which parts of the settings column are open; remembered in this window's own storage. */
const KEY = "mc-groups";

function kept(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}
export const openGroups = new SvelteSet<string>(typeof localStorage === "undefined" ? [] : kept());

export function toggleGroup(id: string): void {
  if (!openGroups.delete(id)) openGroups.add(id);
  try {
    localStorage.setItem(KEY, JSON.stringify([...openGroups]));
  } catch {
    /* only a comfort */
  }
}
