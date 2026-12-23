/** The shapes the Rust app sends (tests/ui.test.mjs holds both sides to each other). */
export type LangPref = "auto" | "tr" | "en";
export type ThemeMode = "system" | "dark" | "light";
export type Design = "neumorphic" | "glass";
export type Accent = "cyan" | "blue" | "teal" | "indigo" | "violet" | "rose" | "orange" | "red" | "green" | "yellow";

export type Kind = "image" | "video" | "audio";
export type Level = "small" | "balanced" | "max";
export type Codec = "h264" | "hevc" | "av1";
export type ImageFormat = "original" | "jpeg" | "webp" | "avif" | "jxl" | "png";
export type AudioFormat = "original" | "aac" | "mp3" | "opus";
export type Make = "video" | "audio" | "gif" | "webp";
export type Metadata = "keep" | "strip_gps" | "strip_all";
export type OutputMode = "folder" | "beside" | "replace";
export type OnExists = "skip" | "rename" | "overwrite";
export type After = "nothing" | "sleep" | "shutdown";
export type Family = "nvenc" | "amf" | "qsv" | "cpu";

/** The settings under their names in config.json (appstate.rs KEYS). */
export interface Settings {
  language: LangPref;
  theme: ThemeMode;
  accent: Accent;
  design: Design;
  show_notifications: boolean;
  auto_update_check: boolean;
  auto_update_install: boolean;
  dismissed_notice: string;
  welcomed: boolean;
  quality_mode: "smart" | "manual";
  quality_level: Level;
  codec: Codec;
  /** "auto" or "2500k" */
  bitrate: string;
  crf: number;
  preset: string;
  /** "Orijinal", "1080p" or "1284px" */
  video_res: string;
  fps: number | null;
  audio_bitrate: string;
  remove_audio: boolean;
  gif_output: "video" | "gif" | "webp";
  audio_format: AudioFormat;
  image_res: string;
  image_format: ImageFormat;
  image_quality: number;
  image_quality_auto: boolean;
  metadata: Metadata;
  /** "off", "discord", "email", "whatsapp" or "7.5mb" */
  target_size: string;
  keep_dates: boolean;
  output_mode: OutputMode;
  beside_suffix: string;
  on_exists: OnExists;
  gpu_mode: "auto" | Family;
  /** 0 = as many as the graphics card likes */
  calm: boolean;
  parallel_videos: number;
  file_type: "all" | "images" | "videos" | "audio";
  scan_subfolders: boolean;
  estimate: boolean;
  open_output_when_done: boolean;
  last_output: string;
  watch_folder: string;
  watch_on: boolean;
  left_panel_collapsed: boolean;
}

export interface Notice {
  id: string;
  text: string;
  url: string;
  level: string;
}

export interface FfmpegView {
  state: "looking" | "found" | "missing" | "loading" | "failed";
  path?: string;
  /** 0…1 while it is loading. */
  done?: number;
  /** A key of the dictionary. */
  error?: string;
}

export interface Hardware {
  works: Family[];
  /** What "automatic" means here. */
  auto: Family;
  cards: { name: string; family: Family | null }[];
}

/** Everything the window shows but the queue. */
export interface AppView {
  rev: number;
  version: string;
  lang: "tr" | "en";
  settings: Settings;
  /** A built-in preset, one of the user's own or "custom". */
  profile: string;
  presets: { id: string; name: string }[];
  autostart: boolean;
  shellMenu: boolean;
  /** The folder the results go to. */
  output: string;
  /** What is added to a name next to the original. */
  suffix: string;
  ffmpeg: FfmpegView;
  /** null until the graphics card has been asked. */
  hardware: Hardware | null;
  after: After;
  watch: { taken: number; missing: boolean };
  /** So far, over all runs. */
  saved: { bytes: number; files: number };
  notice: Notice | null;
  /** Where pictures for this window come from. */
  media: string;
  dataDir: string;
}

// ---------------------------------------------------------------- the queue

export interface Trim {
  start: number;
  end: number;
  total: number;
}

/** One file's exceptions; a missing key is the general setting, `null` is "the original's". */
export interface Overrides {
  videoEdge?: number | null;
  imageEdge?: number | null;
  fps?: number | null;
  removeAudio?: boolean;
  trim?: Trim;
  make?: Make;
  imageFormat?: ImageFormat;
  level?: Level;
}

export interface Facts {
  w: number;
  h: number;
  seconds: number;
  codec: string;
  fps: number | null;
  kbps: number | null;
  hdr: boolean;
  sounds: number;
  offline: boolean;
}

export type Status = "waiting" | "working" | "done" | "kept" | "skipped" | "failed" | "stopped";
export type Phase = "look" | "encode" | "again";

export interface Outcome {
  path: string;
  bytes: number;
  w: number;
  h: number;
  score: number | null;
  how: string;
  notes: string[];
  took: number;
}

export interface Item {
  id: number;
  path: string;
  name: string;
  folder: string;
  ext: string;
  kind: Kind;
  bytes: number;
  facts: Facts | null;
  overrides: Overrides | null;
  make: Make;
  guess: { bytes: number; keep: boolean; score: number | null } | null;
  guessing: boolean;
  status: Status;
  phase: Phase;
  /** 0…1 */
  done: number;
  speed: number | null;
  left: number | null;
  outcome: Outcome | null;
  trouble: { key: string; detail: string } | null;
}

export interface Summary {
  files: number;
  done: number;
  kept: number;
  skipped: number;
  failed: number;
  stopped: number;
  before: number;
  after: number;
  took: number;
  folder: string | null;
  ended: boolean;
}

export interface RunView {
  paused: boolean;
  stopping: boolean;
  done: number;
  left: number | null;
  took: number;
  soFar: Summary;
}

export interface Totals {
  files: number;
  waiting: number;
  bytes: number;
  waitingBytes: number;
  guess: number | null;
  guessing: boolean;
}

/** What is new in the queue since the window asked last. */
export interface Changes {
  rev: number;
  full: boolean;
  items: Item[];
  gone: number[];
  totals: Totals;
  run: RunView | null;
  last: Summary | null;
  adding: boolean;
}

// ---------------------------------------------------------------- before and after

export interface ImageSides {
  before: string;
  after: string;
  beforeBytes: number;
  afterBytes: number;
  beforeSize: [number, number];
  afterSize: [number, number];
  ext: string;
  score: number | null;
  quality: number | null;
  /** Nothing was gained: the original stays. */
  kept: boolean;
}

export interface FilmSides {
  before: string;
  after: string;
  beforeBytes: number;
  afterBytes: number;
  start: number;
  seconds: number;
  score: number | null;
  encoder: string;
}

// ---------------------------------------------------------------- the window

/** Files dragged over the window. */
export interface DragState {
  type: "over" | "drop" | "leave";
  paths: string[];
}

export interface Toast {
  seq: number;
  kind: "info" | "success" | "warn" | "error";
  /** A dictionary key; `arg` fills it (notice.ts). */
  key: string;
  arg: string;
  /** "" | "update" | "show" | "folder" */
  action: string;
  path: string;
  ms: number;
}

/** The desktop notice window (lib.rs `notice_view`). */
export interface NoticeView {
  toast: Toast | null;
  theme: ThemeMode;
  style: Design;
  lang: LangPref;
  accent: Accent;
}

/** What the tray menu shows: "mc://menu-state" while it may be open, "mc://menu-shown" when it has just appeared. */
export interface TrayMenuState {
  windowVisible: boolean;
  /** Percent of the run; null = nothing is running. */
  active: number | null;
  offer: string | null;
  theme: ThemeMode;
  style: Design;
  lang: LangPref;
  accent: Accent;
}

// ---------------------------------------------------------------- updates (updatestate.rs, the family's shape)

export interface UpdateOffer {
  version: string;
  /** Plain text as the server wrote it; may hold several versions as "version\nnote" blocks (updates.ts splitNotes). */
  notes: string;
  size: number | null;
  /** The server wants it installed (never while files are being made smaller). */
  mandatory: boolean;
}

export type UpdatePhaseState = "idle" | "downloading" | "ready" | "installing" | "failed";

export interface UpdateStatus {
  current: string;
  offer: UpdateOffer | null;
  phase: { state: UpdatePhaseState; error?: string };
  done: number;
  total: number;
  /** "session" = a run is on; "window" = the window is open (automatic install). */
  waitingFor: "" | "session" | "window";
  updatedFrom: string;
  dev: boolean;
}
