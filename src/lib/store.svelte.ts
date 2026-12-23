/**
 * The UI's copy of the app's state. The app owns everything (settings, list, runs); the window shows the last state it
 * got and sends changes back. A changed setting shows at once and is saved at once; until the app has answered for it,
 * the states that arrive meanwhile do not overwrite it. The list is asked for in differences (`queue(since)`).
 */
import type { After, AppView, Changes, DragState, Item, Overrides, RunView, Settings, Summary, Toast, Totals } from "./api";
import type { Lang } from "./i18n";
import { call, errorKey, onDrag, onNotify, onOpenSettings, onQueue, onState, type Command } from "./backend";
import { detectSystemLang, resolveAccent, resolveDesign, resolveLang, resolveTheme } from "./prefs";
import { counts, merge, select, shown, type Filter, type Sort } from "./queue";

export type View = "main" | "settings" | "compare";
export type Section = "general" | "files" | "speed" | "update" | "about";
export const SECTIONS: readonly Section[] = ["general", "files", "speed", "update", "about"];

/** The dialog over the window. */
export type Panel =
  | { kind: "trim"; id: number }
  | { kind: "preset" }
  | { kind: "ffmpeg"; only: number[] | null }
  | { kind: "replace"; only: number[] | null }
  | { kind: "stop" }
  | { kind: "pixels"; ids: number[] }
  | { kind: "shutdown" }
  | null;

/** A notice at the bottom of the window. */
export interface WindowToast {
  seq: number;
  kind: Toast["kind"];
  /** A dictionary key (filled with `arg`) or a ready text. */
  text: string;
  arg: string;
  action: string;
  actionLabel: string;
  path: string;
  ms: number;
}

const NOTHING: Totals = { files: 0, waiting: 0, bytes: 0, waitingBytes: 0, guess: null, guessing: false };

let toastSeq = 1;

class Store {
  app = $state.raw<AppView | null>(null);
  /** The settings as shown (may be ahead of `app.settings` while a save is on its way). */
  settings = $state<Settings | null>(null);
  systemDark = $state(false);
  systemLang: Lang = detectSystemLang(typeof navigator !== "undefined" ? navigator.language : "");
  view = $state<View>("main");
  section = $state<Section>("general");
  panel = $state<Panel>(null);
  /** The file the comparison shows. */
  compared = $state(0);

  items = $state.raw<Item[]>([]);
  totals = $state.raw<Totals>(NOTHING);
  run = $state.raw<RunView | null>(null);
  last = $state.raw<Summary | null>(null);
  adding = $state(false);
  /** The result of the last run is shown until the next one or until it is closed. */
  lastOpen = $state(false);

  filter = $state<Filter>("all");
  sort = $state<Sort>("added");
  search = $state("");
  selected = $state.raw<ReadonlySet<number>>(new Set());
  /** Where a Shift+click begins, and the row the arrow keys stand on. */
  anchor = $state<number | null>(null);
  cursor = $state<number | null>(null);

  dragging = $state(false);
  toast = $state<WindowToast | null>(null);

  lang = $derived<Lang>(this.app?.lang ?? resolveLang(this.settings?.language ?? "auto", this.systemLang));
  theme = $derived<"dark" | "light">(resolveTheme(this.settings?.theme ?? "system", this.systemDark));
  design = $derived(resolveDesign(this.settings?.design));
  accent = $derived(resolveAccent(this.settings?.accent));
  counts = $derived(counts(this.items));
  shown = $derived(shown(this.items, this.filter, this.sort, this.search));
  /** The selected files that are still there and in sight. */
  chosen = $derived(this.shown.filter((i) => this.selected.has(i.id)));

  /** Sent, the app has not answered yet. */
  #sending: Partial<Settings> = {};
  #toastTimer: ReturnType<typeof setTimeout> | null = null;
  #rev = 0;
  #pulling = false;
  #again = false;
  /** "Aslının yerine" was agreed to since the window opened. */
  #replaceAgreed = false;

  async init(): Promise<void> {
    if (typeof window !== "undefined" && window.matchMedia) {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      this.systemDark = mq.matches;
      mq.addEventListener("change", (e) => (this.systemDark = e.matches));
    }
    await onState((s) => this.apply(s));
    await onQueue(() => void this.pull());
    await onNotify((t) => this.showToast(t));
    await onDrag((d) => this.drag(d));
    await onOpenSettings(() => {
      this.view = "settings";
      this.section = "general";
    });
    await this.refresh();
    await this.pull();
  }

  apply(s: AppView): void {
    this.app = s;
    this.settings = { ...s.settings, ...this.#sending };
  }

  async refresh(): Promise<void> {
    try {
      this.apply(await call<AppView>("get_state"));
    } catch (e) {
      this.say("error", errorKey(e));
    }
  }

  // ---------------------------------------------------------------- settings

  /** Change settings: shown at once, saved at once. */
  async set(values: Partial<Settings>): Promise<boolean> {
    if (!this.settings) return false;
    this.settings = { ...this.settings, ...values };
    this.#sending = { ...this.#sending, ...values };
    let ok = true;
    try {
      await call("set_settings", { values });
    } catch (e) {
      ok = false;
      this.say("error", errorKey(e));
    }
    const rest: Record<string, unknown> = { ...this.#sending };
    for (const [k, v] of Object.entries(values)) if (rest[k] === v) delete rest[k];
    this.#sending = rest as Partial<Settings>;
    await this.refresh();
    return ok;
  }

  /** Run a command; a failure becomes a notice. Returns undefined on failure. */
  async cmd<T>(cmd: Command, args?: Record<string, unknown> | Uint8Array): Promise<T | undefined> {
    try {
      return await call<T>(cmd, args);
    } catch (e) {
      this.say("error", errorKey(e));
      return undefined;
    }
  }

  async preset(id: string): Promise<void> {
    await this.cmd("apply_preset", { id });
    await this.refresh();
  }

  // ---------------------------------------------------------------- the list

  /** Asks for what is new; a change that comes while the answer is on its way is asked for right after. */
  async pull(): Promise<void> {
    if (this.#pulling) {
      this.#again = true;
      return;
    }
    this.#pulling = true;
    try {
      do {
        this.#again = false;
        this.take(await call<Changes>("queue", { since: this.#rev }));
      } while (this.#again);
    } catch {
      /* the app is still starting: its first queue event asks again */
    } finally {
      this.#pulling = false;
    }
  }

  take(c: Changes): void {
    this.#rev = c.rev;
    this.items = merge(this.items, c);
    this.totals = c.totals;
    if (this.run && !c.run && c.last) this.lastOpen = true;
    if (c.run && !this.run) this.lastOpen = false;
    this.run = c.run;
    this.last = c.last;
    this.adding = c.adding;
    if (!this.items.length) {
      this.lastOpen = false;
      this.filter = "all";
      this.search = "";
    }
    if (this.filter === "trouble" && !this.counts.trouble) this.filter = "all";
    if (this.selected.size && (c.full || c.gone.length)) {
      const there = new Set(this.items.map((i) => i.id));
      this.selected = new Set([...this.selected].filter((id) => there.has(id)));
    }
  }

  choose(id: number, how: "only" | "too" | "upto" = "only"): void {
    this.selected = select(this.shown.map((i) => i.id), this.selected, this.anchor, id, how);
    if (how !== "upto") this.anchor = id;
    this.cursor = id;
  }
  chooseAll(): void {
    this.selected = new Set(this.shown.map((i) => i.id));
  }
  chooseNone(): void {
    this.selected = new Set();
  }

  async add(paths: string[]): Promise<void> {
    if (!paths.length) return;
    this.view = "main";
    const n = await this.cmd<number>("add_paths", { paths });
    if (n === 0) this.say("info", "nothing_added");
  }
  async pick(folder: boolean): Promise<void> {
    await this.cmd<number>("pick", { folder });
  }
  /** Ctrl+V: files copied in Explorer, or a picture. */
  async paste(picture: Blob | null): Promise<void> {
    const n = await this.cmd<number | null>("paste_files");
    if (n === undefined) return;
    if (n !== null) {
      this.view = "main";
      if (!n) this.say("info", "nothing_added");
      return;
    }
    if (!picture) return this.say("info", "nothing_to_paste");
    this.view = "main";
    await this.cmd("paste_image", new Uint8Array(await picture.arrayBuffer()));
  }

  async remove(ids: number[]): Promise<void> {
    if (ids.length) await this.cmd("remove", { ids });
  }
  async except(ids: number[], change: { [K in keyof Overrides]: Overrides[K] | "unset" }): Promise<void> {
    if (ids.length) await this.cmd("set_overrides", { ids, change });
  }

  compare(id: number): void {
    this.compared = id;
    this.view = "compare";
  }

  // ---------------------------------------------------------------- the run

  /** "Başlat": what is asked first (replacing the originals, fetching ffmpeg) opens its own dialog. */
  async start(only: number[] | null = null, withoutFilms = false): Promise<void> {
    if (this.settings?.output_mode === "replace" && !this.#replaceAgreed) {
      this.panel = { kind: "replace", only };
      return;
    }
    try {
      const n = await call<number>("start", { only, withoutFilms });
      this.panel = null;
      if (!n) this.say("info", "nothing_waiting");
    } catch (e) {
      const key = errorKey(e);
      if (key === "needs_ffmpeg") this.panel = { kind: "ffmpeg", only };
      else this.say("error", key);
    }
  }
  agreeToReplace(only: number[] | null): Promise<void> {
    this.#replaceAgreed = true;
    this.panel = null;
    return this.start(only);
  }

  async setAfter(what: After): Promise<void> {
    await this.cmd("set_after", { what });
    await this.refresh();
  }

  async copyResults(ids: number[]): Promise<void> {
    const n = await this.cmd<number>("copy_results", { ids });
    if (n) this.say("success", "results_copied", { arg: String(n), ms: 2500 });
  }

  drag(d: DragState): void {
    this.dragging = d.type === "over" && !this.panel;
    if (d.type === "drop" && !this.panel) void this.add(d.paths);
  }

  // ---------------------------------------------------------------- notices

  /** A notice from the app (a dictionary key with its argument). What a run did stands in the bar already. */
  showToast(t: Toast): void {
    if (t.key.startsWith("run_") && this.view === "main") return;
    if (t.key === "shutting_down") {
      this.panel = { kind: "shutdown" };
      return;
    }
    this.toast = { seq: toastSeq++, kind: t.kind, text: t.key, arg: t.arg, action: t.action === "show" ? "" : t.action, actionLabel: "", path: t.path, ms: t.ms || 4000 };
    this.#arm();
  }

  /** A notice of the window itself; `text` is a key or a ready sentence. */
  say(kind: Toast["kind"], text: string, extra: Partial<WindowToast> = {}): void {
    this.toast = { seq: toastSeq++, kind, text, arg: "", action: "", actionLabel: "", path: "", ms: kind === "error" ? 6000 : 3500, ...extra };
    this.#arm();
  }

  hideToast(): void {
    if (this.#toastTimer !== null) clearTimeout(this.#toastTimer);
    this.#toastTimer = null;
    this.toast = null;
  }

  /** Hovering a notice holds it; leaving it starts its time again. */
  holdToast(hold: boolean): void {
    if (hold) {
      if (this.#toastTimer !== null) clearTimeout(this.#toastTimer);
      this.#toastTimer = null;
    } else this.#arm();
  }

  #arm(): void {
    if (this.#toastTimer !== null) clearTimeout(this.#toastTimer);
    const seq = this.toast?.seq;
    this.#toastTimer = setTimeout(() => {
      if (this.toast?.seq === seq) this.toast = null;
    }, this.toast?.ms ?? 4000);
  }

  /** Window commands answer with nothing. */
  async win(cmd: "window_minimize" | "window_toggle_maximize" | "window_hide" | "window_start_drag" | "quit_app"): Promise<void> {
    try {
      await call(cmd);
    } catch {
      /* the window commands are best effort */
    }
  }
}

export const store = new Store();
