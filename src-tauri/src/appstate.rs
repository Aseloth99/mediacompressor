//! What the running app keeps: the settings (`config.json`, the same file as 1.x), the engine with the queue, ffmpeg,
//! the watched folder, the previews and the update. Every change the window must see bumps `rev`; the emitter (lib.rs)
//! sends the new state. The queue has a clock of its own (`Engine::rev`): the window asks for what changed.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use mc_core::config::{self, Config};
use mc_core::job::{self, AfterJob, OutputMode, Settings};
use mc_core::kinds::Filter;
use mc_core::names::{Where, common_root};
use mc_core::{profiles, target};
use mc_engine::{Engine, Plan, Summary};
use mc_video::{Control, Family};
use serde_json::{Map, Value, json};

use crate::media::Media;
use crate::updatestate::UpdateState;
use crate::{toast, tray, watch};

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The app's identifier (single instance, WebView data): every test copy (`MEDIACOMPRESSOR_HOME`) has its own.
pub fn identifier() -> String {
    if !config::is_isolated() {
        return crate::IDENTIFIER.into();
    }
    let home = config::config_dir().display().to_string().to_lowercase();
    let sum = ring::digest::digest(&ring::digest::SHA256, home.as_bytes());
    let id: String = sum.as_ref()[..4].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}.test-{id}", crate::IDENTIFIER)
}

/// 1.x's name of the folder on the desktop.
pub fn output_word() -> &'static str {
    crate::lang::t("sıkıştırılmış", "compressed")
}

/// ffmpeg on this computer.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Ffmpeg {
    #[default]
    Looking,
    Found(PathBuf),
    Missing,
    Loading(f64),
    /// A word of the UI's dictionary.
    Failed(&'static str),
}

/// What this computer can encode with; known a few seconds after the start.
#[derive(Debug, Clone, PartialEq)]
pub struct Hardware {
    pub works: Vec<Family>,
    /// What "automatic" means here.
    pub auto: Family,
    pub cards: Vec<(String, Option<Family>)>,
}

pub struct AppState {
    config: Mutex<Config>,
    /// The settings file as we last read or wrote it (the command line changes it too).
    config_seen: Mutex<Option<SystemTime>>,
    pub engine: OnceLock<Arc<Engine>>,
    pub ffmpeg: Mutex<Ffmpeg>,
    pub ffmpeg_job: Mutex<Option<Control>>,
    pub hardware: Mutex<Option<Hardware>>,
    /// Folders and files as they were given; below their common folder the folders are kept in the output.
    sources: Mutex<Vec<PathBuf>>,
    /// What happens after this run; never kept.
    pub after: Mutex<AfterJob>,
    pub watch: watch::Watch,
    /// Runs asked for in Explorer while another one is on: the files and the preset.
    pub later: Mutex<std::collections::VecDeque<(Vec<u64>, String)>>,
    pub media: Media,
    pub awake: Mutex<Option<mc_engine::power::Awake>>,
    pub first_run: bool,
    pub rev: AtomicU64,
    /// Bumped by window shows, so the state goes out right away.
    pub kick: AtomicU64,
    pub quitting: AtomicBool,
    pub tray_hint_shown: AtomicBool,
    pub update: UpdateState,
    pub declined_file: PathBuf,
    /// Started by an update (`--updated <old version>`): the version it came from, "" otherwise.
    pub updated_from: String,
    /// `%APPDATA%\MediaCompressor`: the settings, the log, the update check's time stamp.
    pub dir: PathBuf,
    pub menu: tray::MenuShared,
    pub toasts: toast::Toasts,
}

/// The settings the window may change, by their names in config.json.
pub const KEYS: &[&str] = &[
    "language", "theme", "accent", "design", "show_notifications", "auto_update_check", "auto_update_install", "dismissed_notice", "welcomed",
    "quality_mode", "quality_level", "codec", "bitrate", "crf", "preset", "video_res", "fps", "audio_bitrate", "remove_audio", "gif_output",
    "audio_format", "image_res", "image_format", "image_quality", "image_quality_auto", "metadata", "target_size", "keep_dates", "output_mode",
    "beside_suffix", "on_exists", "gpu_mode", "calm", "parallel_videos", "file_type", "scan_subfolders", "estimate", "open_output_when_done",
    "last_output", "watch_folder", "watch_on", "left_panel_collapsed",
];

/// Kept by "Varsayılanlara Dön": they say what happened, not what is liked.
const KEPT: &[&str] = &["dismissed_notice", "welcomed"];

/// 1.x's ten colours, in its order.
pub const ACCENTS: [&str; 10] = ["cyan", "blue", "teal", "indigo", "violet", "rose", "orange", "red", "green", "yellow"];

/// Checks a value for a setting; `Err` is a key of the UI's dictionary.
pub fn checked(key: &str, v: &Value) -> Result<Value, &'static str> {
    const BAD: &str = "invalid_value";
    let text = || v.as_str().map(str::trim).ok_or(BAD);
    let one_of = |list: &[&str]| text().and_then(|t| list.contains(&t).then(|| t.into()).ok_or(BAD));
    let whole = |low: u64, high: u64| v.as_u64().filter(|n| (low..=high).contains(n)).map(Value::from).ok_or(BAD);
    macro_rules! word { ($t:ty) => { text().and_then(|t| <$t>::parse(t).map(|w| w.word().into()).ok_or(BAD)) }; }
    match key {
        "language" => one_of(&["auto", "tr", "en"]),
        "theme" => one_of(&["system", "dark", "light"]),
        "design" => one_of(&["neumorphic", "glass"]),
        "accent" => one_of(&ACCENTS),
        "file_type" => one_of(&["all", "images", "videos", "audio"]),
        "quality_mode" => word!(job::QualityMode),
        "quality_level" => word!(job::Level),
        "codec" => word!(job::Codec),
        "preset" => word!(job::Preset),
        "image_format" => word!(job::ImageFormat),
        "audio_format" => word!(job::AudioFormat),
        "metadata" => word!(job::Metadata),
        "output_mode" => word!(job::OutputMode),
        "on_exists" => word!(job::OnExists),
        "gif_output" => one_of(&["video", "gif", "webp"]),
        "gpu_mode" => one_of(&["auto", "cpu", "nvenc", "amf", "qsv"]),
        "bitrate" => match text()? {
            "auto" => Ok("auto".into()),
            t => job::parse_kbps(t).filter(|k| (100..=200_000).contains(k)).map(|k| format!("{k}k").into()).ok_or(BAD),
        },
        "audio_bitrate" => job::parse_kbps(text()?).filter(|k| (24..=512).contains(k)).map(|k| format!("{k}k").into()).ok_or(BAD),
        "crf" => whole(0, 51),
        "image_quality" => whole(1, 100),
        "parallel_videos" => whole(0, 4),
        "fps" if v.is_null() => Ok(Value::Null),
        "fps" => v.as_f64().filter(|f| (1.0..=240.0).contains(f)).map(|_| v.clone()).ok_or(BAD),
        "video_res" | "image_res" => match text()? {
            "Orijinal" => Ok("Orijinal".into()),
            t => profiles::parse_res(t).map(|_| t.into()).ok_or(BAD),
        },
        "target_size" => match text()? {
            "off" => Ok("off".into()),
            t => Some(target::normalize(t)).filter(|n| n != "off").map(Value::from).ok_or("invalid_size"),
        },
        "last_output" | "watch_folder" => match text()? {
            t if t.is_empty() || Path::new(t).is_absolute() => Ok(t.into()),
            _ => Err("folder_not_absolute"),
        },
        "beside_suffix" => {
            // (leading space wanted: " - küçük")
            let t = v.as_str().ok_or(BAD)?;
            let bad = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
            (t.chars().count() <= 40 && !t.contains(bad) && !t.ends_with('.')).then(|| t.trim_end().into()).ok_or("invalid_suffix")
        }
        "dismissed_notice" => text().map(Value::from),
        _ if KEYS.contains(&key) => v.as_bool().map(Value::from).ok_or(BAD),
        _ => Err(BAD),
    }
}

/// A checked list of settings, for a preset or a preview.
pub fn checked_all(m: &Map<String, Value>) -> Result<Map<String, Value>, &'static str> {
    m.iter().map(|(k, v)| checked(k, v).map(|v| (k.clone(), v))).collect()
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

impl AppState {
    pub fn load(update: UpdateState, declined_file: PathBuf, updated_from: String) -> AppState {
        let file = config::config_dir().join("config.json");
        let first_run = !file.exists();
        let config = Config::open();
        crate::lang::set_turkish(crate::lang::ui_turkish(&config.text("language")));
        AppState {
            config_seen: Mutex::new(modified(&file)),
            config: Mutex::new(config),
            engine: OnceLock::new(),
            ffmpeg: Mutex::default(),
            ffmpeg_job: Mutex::default(),
            hardware: Mutex::default(),
            sources: Mutex::default(),
            after: Mutex::default(),
            watch: watch::Watch::default(),
            later: Mutex::default(),
            media: Media::new(config::data_dir().join("preview")),
            awake: Mutex::default(),
            first_run,
            rev: AtomicU64::new(1),
            kick: AtomicU64::new(0),
            quitting: AtomicBool::new(false),
            tray_hint_shown: AtomicBool::new(false),
            update,
            declined_file,
            updated_from,
            dir: config::config_dir(),
            menu: tray::MenuShared::new(),
            toasts: toast::Toasts::new(),
        }
    }

    pub fn bump(&self) {
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    pub fn engine(&self) -> Option<&Arc<Engine>> {
        self.engine.get()
    }

    pub fn with_config<R>(&self, f: impl FnOnce(&Config) -> R) -> R {
        f(&lock(&self.config))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.with_config(|c| c.flag(key))
    }

    pub fn text(&self, key: &str) -> String {
        self.with_config(|c| c.text(key))
    }

    pub fn settings(&self) -> Settings {
        self.with_config(Config::settings)
    }

    // ---------------------------------------------------------------- settings

    fn write(&self, changes: impl IntoIterator<Item = (String, Value)>) -> Result<(), String> {
        self.reload_external();
        {
            let mut c = lock(&self.config);
            let done = c.set(changes);
            *lock(&self.config_seen) = modified(c.path());
            if let Err(e) = done {
                crate::log_tagged(&self.dir, "settings", &format!("save failed: {e}"));
                return Err("save_failed".into());
            }
        }
        self.config_changed();
        Ok(())
    }

    /// One setting from the window or the tray; everything that uses it follows at once.
    pub fn set(&self, key: &str, value: &Value) -> Result<(), String> {
        self.set_all(&Map::from_iter([(key.to_string(), value.clone())]))
    }

    pub fn set_all(&self, changes: &Map<String, Value>) -> Result<(), String> {
        let mut m = checked_all(changes)?;
        // a value of a preset changed by hand: it is the user's own from now on
        if m.keys().any(|k| profiles::KEYS.contains(&k.as_str())) {
            let now = self.with_config(|c| {
                let mut all = c.values().clone();
                all.extend(m.clone());
                self.preset_of(&all, &c.text("profile"))
            });
            m.insert("profile".into(), now.into());
        }
        self.write(m)
    }

    /// The preset these settings are, the current one first ("custom" when they are none).
    fn preset_of(&self, all: &Map<String, Value>, current: &str) -> String {
        let same = |id: &str, own: &Map<String, Value>| {
            preset_values(id, own).is_some_and(|p| p.iter().all(|(k, v)| all.get(k) == Some(v)))
        };
        if same(current, all) { current.into() } else { profiles::CUSTOM.into() }
    }

    pub fn apply_preset(&self, id: &str) -> Result<(), String> {
        let mut m = self.with_config(|c| preset_values(id, c.values())).ok_or("preset_gone")?;
        m.insert("profile".into(), id.into());
        self.write(m)
    }

    /// Keeps the current settings under a name of the user's; the same name again replaces the old one.
    pub fn save_preset(&self, name: &str) -> Result<String, String> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
        if name.is_empty() {
            return Err("name_empty".into());
        }
        let (mut list, values) = self.with_config(|c| {
            let values: Map<String, Value> = profiles::KEYS.iter().map(|k| (k.to_string(), c.get(k).clone())).collect();
            (c.get("user_presets").as_array().cloned().unwrap_or_default(), values)
        });
        let same = |p: &Value| p["name"].as_str().is_some_and(|n| n.to_lowercase() == name.to_lowercase());
        let id = match list.iter().find(|p| same(p)).and_then(|p| p["id"].as_str()) {
            Some(id) => id.to_string(),
            None => {
                let next = list.iter().filter_map(|p| p["id"].as_str()?.strip_prefix("own-")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
                format!("own-{next}")
            }
        };
        list.retain(|p| !same(p));
        list.push(json!({"id": id, "name": name, "values": values}));
        self.write([("user_presets".to_string(), Value::Array(list)), ("profile".to_string(), id.as_str().into())])?;
        Ok(id)
    }

    pub fn delete_preset(&self, id: &str) -> Result<(), String> {
        let (mut list, current) = self.with_config(|c| (c.get("user_presets").as_array().cloned().unwrap_or_default(), c.text("profile")));
        list.retain(|p| p["id"].as_str() != Some(id));
        let mut m = vec![("user_presets".to_string(), Value::Array(list))];
        if current == id {
            m.push(("profile".into(), profiles::CUSTOM.into()));
        }
        self.write(m)
    }

    /// Back to the defaults; own presets and what the files saved so far stay.
    pub fn reset(&self) -> Result<(), String> {
        let d = config::defaults();
        let mut m: Map<String, Value> = KEYS.iter().filter(|k| !KEPT.contains(k)).filter_map(|k| Some((k.to_string(), d.get(*k)?.clone()))).collect();
        m.insert("profile".into(), "balanced".into());
        self.write(m)
    }

    /// Without the checks of `set`: values the app itself keeps.
    pub fn set_raw(&self, key: &str, value: Value) {
        let mut c = lock(&self.config);
        let _ = c.set([(key.to_string(), value)]);
        *lock(&self.config_seen) = modified(c.path());
    }

    pub fn config_changed(&self) {
        let (language, settings, guess) = self.with_config(|c| (c.text("language"), c.settings(), c.flag("estimate")));
        crate::lang::set_turkish(crate::lang::ui_turkish(&language));
        mc_engine::set_calm(self.flag("calm"));
        if let Some(e) = self.engine() {
            e.apply(settings, guess);
        }
        self.bump();
    }

    /// The file changed outside the app (an editor): used if it is readable, left alone if not.
    pub fn reload_external(&self) {
        {
            let mut c = lock(&self.config);
            let now = modified(c.path());
            let mut seen = lock(&self.config_seen);
            if now.is_none() || *seen == now {
                return;
            }
            if !c.reload() {
                // nothing new, or half written: looked at again when it changes again
                *seen = now;
                return;
            }
            *seen = now;
        }
        self.config_changed();
    }

    // ---------------------------------------------------------------- the queue

    pub fn output_dir(&self) -> PathBuf {
        let own = self.text("last_output");
        if !own.is_empty() {
            return own.into();
        }
        if config::is_isolated() {
            return config::data_dir().join(output_word());
        }
        crate::system::desktop().unwrap_or_else(|| std::env::home_dir().unwrap_or_default()).join(output_word())
    }

    /// Reads folders: not for the window's own thread.
    pub fn add(&self, paths: &[PathBuf]) -> usize {
        let Some(e) = self.engine() else { return 0 };
        let (filter, deep) = self.with_config(|c| (Filter::parse(&c.text("file_type")), c.flag("scan_subfolders")));
        {
            let mut s = lock(&self.sources);
            if e.is_empty() {
                s.clear();
            }
            s.extend(paths.iter().cloned());
            s.sort();
            s.dedup();
        }
        let out = Some(self.output_dir()).filter(|o| !paths.iter().any(|p| mc_core::names::key(p) == mc_core::names::key(o)));
        let n = e.add(paths, filter, deep, out.as_deref()).len();
        self.bump();
        n
    }

    pub fn suffix(&self) -> String {
        Some(self.with_config(|c| c.text("beside_suffix"))).filter(|s| !s.is_empty()).unwrap_or_else(|| crate::lang::t(" - küçük", " - small").into())
    }

    pub fn plan(&self, only: Option<Vec<u64>>) -> Plan {
        let s = self.settings();
        let place = match s.output {
            OutputMode::Folder => Where::Folder { dir: self.output_dir(), root: common_root(&lock(&self.sources)) },
            OutputMode::Beside => Where::Beside { suffix: self.suffix() },
            OutputMode::Replace => Where::InPlace,
        };
        Plan { place, suffix: self.suffix(), on_exists: s.on_exists, keep_dates: s.keep_dates, only, settings: None }
    }

    /// Something is being worked on, fetched or shown: updates and "Çıkış" ask first.
    pub fn busy(&self) -> bool {
        self.engine().is_some_and(|e| e.is_running()) || matches!(*lock(&self.ffmpeg), Ffmpeg::Loading(_))
    }

    /// The finished run is added to what was saved so far.
    pub fn remember(&self, s: &Summary) {
        let saved = s.before.saturating_sub(s.after);
        let (bytes, files) = self.with_config(|c| (c.get("saved_bytes").as_u64().unwrap_or(0), c.get("saved_files").as_u64().unwrap_or(0)));
        if s.done > 0 {
            let mut c = lock(&self.config);
            let _ = c.set([("saved_bytes".to_string(), (bytes + saved).into()), ("saved_files".to_string(), (files + s.done as u64).into())]);
            *lock(&self.config_seen) = modified(c.path());
        }
        self.bump();
    }

    pub fn menu_state(&self, window_visible: bool) -> tray::MenuState {
        let offer = self.update.offer().map(|o| o.version);
        let run = self.engine().map(|e| (e.is_running(), e.percent()));
        self.with_config(|c| tray::menu_state(c, run.filter(|r| r.0).map(|r| r.1), window_visible, offer))
    }

    // ---------------------------------------------------------------- the window's view

    /// Everything the window shows but the queue (`AppView` in src/lib/api.ts).
    pub fn view(&self, autostart: bool) -> Value {
        let lang = if crate::lang::turkish() { "tr" } else { "en" };
        let d = config::defaults();
        let (settings, presets, profile, dismissed, saved) = self.with_config(|c| {
            let settings: Map<String, Value> = KEYS.iter().map(|k| {
                let v = c.get(k);
                (k.to_string(), checked(k, v).unwrap_or_else(|_| d.get(*k).cloned().unwrap_or(Value::Null)))
            }).collect();
            let own: Vec<Value> = c.get("user_presets").as_array().into_iter().flatten().filter(|p| p["id"].is_string() && p["name"].is_string())
                .map(|p| json!({"id": p["id"], "name": p["name"]})).collect();
            (settings, own, c.text("profile"), c.text("dismissed_notice"), json!({"bytes": c.get("saved_bytes"), "files": c.get("saved_files")}))
        });
        let notice = crate::updater::last_notice()
            .and_then(|n| crate::remote_notice::parse_notice(&n, lang, chrono::Utc::now().timestamp()))
            .filter(|n| n.id != dismissed);
        let ffmpeg = match &*lock(&self.ffmpeg) {
            Ffmpeg::Looking => json!({"state": "looking"}),
            Ffmpeg::Found(p) => json!({"state": "found", "path": p}),
            Ffmpeg::Missing => json!({"state": "missing"}),
            Ffmpeg::Loading(d) => json!({"state": "loading", "done": d}),
            Ffmpeg::Failed(e) => json!({"state": "failed", "error": e}),
        };
        let hardware = lock(&self.hardware).as_ref().map(|h| json!({
            "works": h.works.iter().map(|f| f.word()).collect::<Vec<_>>(),
            "auto": h.auto.word(),
            "cards": h.cards.iter().map(|(n, f)| json!({"name": n, "family": f.map(Family::word)})).collect::<Vec<_>>(),
        }));
        json!({
            "rev": self.rev.load(Ordering::Relaxed),
            "version": env!("CARGO_PKG_VERSION"),
            "lang": lang,
            "settings": settings,
            "profile": profile,
            "presets": presets,
            "autostart": autostart,
            "shellMenu": crate::shellmenu::is_enabled(),
            "output": self.output_dir(),
            "suffix": self.suffix(),
            "ffmpeg": ffmpeg,
            "hardware": hardware,
            "after": lock(&self.after).word(),
            "watch": self.watch.view(),
            "saved": saved,
            "notice": notice,
            "media": self.media.base(),
            "dataDir": self.dir,
        })
    }
}

impl AppState {
    /// The settings a run from Explorer uses: the current ones, or a preset over them.
    pub fn settings_with(&self, preset: &str) -> Settings {
        self.with_config(|c| {
            let mut all = c.values().clone();
            if let Some(p) = preset_values(preset, c.values()) {
                all.extend(p);
            }
            Settings::from_map(&all)
        })
    }
}

/// The settings of a built-in preset or one of the user's own (`all` = config.json's values).
fn preset_values(id: &str, all: &Map<String, Value>) -> Option<Map<String, Value>> {
    profiles::values(id).or_else(|| {
        let own = all.get("user_presets")?.as_array()?.iter().find(|p| p["id"].as_str() == Some(id))?;
        let values: Map<String, Value> = own["values"].as_object()?.iter().filter(|(k, _)| profiles::KEYS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        checked_all(&values).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_checks_its_value() {
        let d = config::defaults();
        for key in KEYS {
            let v = d.get(*key).unwrap_or_else(|| panic!("{key} has no default"));
            assert_eq!(checked(key, v).as_ref(), Ok(v), "{key}: its own default is refused");
            assert!(checked(key, &json!([1])).is_err(), "{key} takes a list");
        }
        for (key, bad) in [("crf", json!(52)), ("image_quality", json!(0)), ("video_res", json!("büyük")), ("fps", json!(0)), ("codec", json!("vp9")), ("nope", json!(true))] {
            assert!(checked(key, &bad).is_err(), "{key} {bad}");
        }
        assert_eq!(checked("last_output", &json!(r"belgeler\x")), Err("folder_not_absolute"));
        assert_eq!(checked("beside_suffix", &json!("a/b")), Err("invalid_suffix"));
        assert_eq!(checked("beside_suffix", &json!(" - mini ")), Ok(json!(" - mini")));
        assert_eq!(checked("bitrate", &json!("4000")), Ok(json!("4000k")));
        assert_eq!(checked("target_size", &json!("25 MB")), Ok(json!(target::normalize("25 MB"))));
        assert_eq!(checked("target_size", &json!("çok")), Err("invalid_size"));
    }

    #[test]
    fn presets_are_settings_the_window_could_set_too() {
        for id in profiles::BUILT_IN {
            let v = preset_values(id, &Map::new()).unwrap();
            assert_eq!(checked_all(&v).as_ref(), Ok(&v), "{id}");
            assert!(v.keys().all(|k| KEYS.contains(&k.as_str())), "{id}");
        }
        assert!(preset_values("custom", &Map::new()).is_none());
    }
}
