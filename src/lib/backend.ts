/**
 * The only door to the Rust app. Inside the app it is Tauri's `invoke` and the "mc://..." events; in the vite dev
 * server without Tauri (screenshots, layout work) a mock answers instead. The mock is imported dynamically behind
 * `import.meta.env.DEV`, so a production build does not contain it.
 */
import type { AppView, DragState, NoticeView, Toast, TrayMenuState, UpdateStatus } from "./api";

/** Every command the app offers (tests check that both sides agree). */
export const COMMANDS = [
  "get_state",
  "queue",
  "set_settings",
  "reset_settings",
  "apply_preset",
  "save_preset",
  "delete_preset",
  "set_autostart",
  "set_shell_menu",
  "add_paths",
  "pick",
  "paste_files",
  "paste_image",
  "remove",
  "clear",
  "set_overrides",
  "again",
  "front",
  "start",
  "pause",
  "stop",
  "stop_item",
  "set_after",
  "cancel_shutdown",
  "open_item",
  "show_item",
  "open_output",
  "open_data_folder",
  "open_folder",
  "open_link",
  "pick_folder",
  "copy_results",
  "drag_results",
  "copy_text",
  "compare_image",
  "compare_size",
  "compare_film",
  "compare_end",
  "ffmpeg_download",
  "ffmpeg_cancel",
  "can_replace",
  "notice_state",
  "notice_size",
  "notice_hide",
  "notice_action",
  "window_minimize",
  "window_toggle_maximize",
  "window_hide",
  "window_start_drag",
  "quit_app",
  "get_update",
  "check_update_now",
  "start_update",
  "install_update_now",
  "cancel_update",
  "decline_update",
  "tray_menu_state",
  "tray_menu_action",
  "tray_menu_size",
  "tray_menu_hide",
] as const;
export type Command = (typeof COMMANDS)[number];

export const STATE_EVENT = "mc://state";
export const QUEUE_EVENT = "mc://queue";
export const UPDATE_EVENT = "mc://update";
export const OPEN_UPDATE_EVENT = "mc://open-update";
export const OPEN_SETTINGS_EVENT = "mc://open-settings";
export const NOTIFY_EVENT = "mc://notify";
export const TOAST_EVENT = "mc://toast";
export const MENU_STATE_EVENT = "mc://menu-state";
export const MENU_SHOWN_EVENT = "mc://menu-shown";

type Off = () => void;

export interface Backend {
  /** Bytes go as they are (a pasted picture). */
  call(cmd: Command, args?: Record<string, unknown> | Uint8Array): Promise<unknown>;
  onState(cb: (s: AppView) => void): Promise<Off>;
  /** The queue changed: its new number (read `queue`). */
  onQueue(cb: (rev: number) => void): Promise<Off>;
  /** Files dragged over this window. */
  onDrag(cb: (d: DragState) => void): Promise<Off>;
  onUpdate(cb: (u: UpdateStatus) => void): Promise<Off>;
  onOpenUpdate(cb: () => void): Promise<Off>;
  onOpenSettings(cb: () => void): Promise<Off>;
  onNotify(cb: (t: Toast) => void): Promise<Off>;
  /** The notice window: what it shows changed. */
  onNotice(cb: (n: NoticeView) => void): Promise<Off>;
  /** The tray menu window: its state changed (`shown` false) or it is being shown (`shown` true). */
  onMenu(cb: (state: TrayMenuState, shown: boolean) => void): Promise<Off>;
}

const inTauri = (): boolean => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let chosen: Promise<Backend> | null = null;

function backend(): Promise<Backend> {
  if (chosen) return chosen;
  if (inTauri()) {
    chosen = (async () => {
      const { invoke } = await import("@tauri-apps/api/core");
      const { listen } = await import("@tauri-apps/api/event");
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      const on =
        <T>(name: string) =>
        async (cb: (p: T) => void): Promise<Off> =>
          listen<T>(name, (e) => cb(e.payload));
      return {
        call: (cmd, args) => invoke(cmd, args ?? {}),
        onState: on<AppView>(STATE_EVENT),
        onQueue: on<number>(QUEUE_EVENT),
        onDrag: async (cb) =>
          getCurrentWebview().onDragDropEvent((e) => {
            const p = e.payload;
            cb({ type: p.type === "leave" ? "leave" : p.type === "drop" ? "drop" : "over", paths: p.type === "drop" ? p.paths : [] });
          }),
        onUpdate: on<UpdateStatus>(UPDATE_EVENT),
        onOpenUpdate: async (cb) => listen(OPEN_UPDATE_EVENT, () => cb()),
        onOpenSettings: async (cb) => listen(OPEN_SETTINGS_EVENT, () => cb()),
        onNotify: on<Toast>(NOTIFY_EVENT),
        onNotice: on<NoticeView>(TOAST_EVENT),
        onMenu: async (cb) => {
          const offs = await Promise.all([
            listen<TrayMenuState>(MENU_STATE_EVENT, (e) => cb(e.payload, false)),
            listen<TrayMenuState>(MENU_SHOWN_EVENT, (e) => cb(e.payload, true)),
          ]);
          return () => offs.forEach((off) => off());
        },
      } satisfies Backend;
    })();
  } else if (import.meta.env.DEV) {
    chosen = import("./mock").then((m) => m.createMock(window.location.search));
  } else {
    chosen = Promise.reject(new Error("The MediaCompressor UI runs inside the MediaCompressor app only"));
  }
  return chosen;
}

/** Run a command of the app. */
export async function call<T = unknown>(cmd: Command, args?: Record<string, unknown> | Uint8Array): Promise<T> {
  return (await (await backend()).call(cmd, args)) as T;
}

export const onState = async (cb: (s: AppView) => void): Promise<Off> => (await backend()).onState(cb);
export const onQueue = async (cb: (rev: number) => void): Promise<Off> => (await backend()).onQueue(cb);
export const onDrag = async (cb: (d: DragState) => void): Promise<Off> => (await backend()).onDrag(cb);
export const onUpdate = async (cb: (u: UpdateStatus) => void): Promise<Off> => (await backend()).onUpdate(cb);
export const onOpenUpdate = async (cb: () => void): Promise<Off> => (await backend()).onOpenUpdate(cb);
export const onOpenSettings = async (cb: () => void): Promise<Off> => (await backend()).onOpenSettings(cb);
export const onNotify = async (cb: (t: Toast) => void): Promise<Off> => (await backend()).onNotify(cb);
export const onNotice = async (cb: (n: NoticeView) => void): Promise<Off> => (await backend()).onNotice(cb);
export const onMenu = async (cb: (state: TrayMenuState, shown: boolean) => void): Promise<Off> => (await backend()).onMenu(cb);

/** The error key a failed command threw (the app throws dictionary keys as strings). */
export function errorKey(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
