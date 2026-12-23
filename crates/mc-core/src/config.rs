//! `config.json`, shared with 1.x: its keys keep their meaning, unknown ones stay, every save leaves a `.bak`, a damaged
//! file is put aside.
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::{env, fs};

use serde_json::{Map, Value, json};

use crate::{APP_ID, LEGACY_APP_ID, profiles, target};

pub fn defaults() -> Map<String, Value> {
    let mut m = match json!({
        // 1.x's
        "language": "auto", "theme": "system", "start_with_windows": false, "show_notifications": true, "auto_update_check": true,
        "auto_update_install": true, "dismissed_notice": "", "declined_update_version": null, "last_update_check": null,
        "profile": "balanced", "file_type": "all", "preset": "slow", "scan_subfolders": true, "gpu_mode": "auto", "send_to": false,
        "pending_paths": [], "accent": "cyan", "last_input": "", "last_output": "", "recent_folders": [], "open_output_when_done": false,
        "left_panel_collapsed": false,
        // 2.0's
        "design": "neumorphic", "output_mode": "folder", "on_exists": "skip", "keep_dates": true, "estimate": true, "calm": true, "parallel_videos": 0,
        "shell_menu": false, "user_presets": [], "watch_folder": "", "watch_on": false, "saved_bytes": 0, "saved_files": 0, "window": null,
        "welcomed": false, "beside_suffix": "",
    }) {
        Value::Object(m) => m,
        _ => unreachable!("an object literal"),
    };
    m.extend(profiles::values("balanced").unwrap_or_default());
    m
}

/// Writes through a temporary file next to the target, so a crash leaves the old or the new content, never half.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let temp = path.with_file_name(name);
    let mut result = fs::File::create(&temp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    // antivirus and indexers hold fresh files for a moment
    for wait in [20, 50, 100, 200, 400, 0] {
        if result.is_err() {
            break;
        }
        match fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(e) if wait == 0 => result = Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(wait)),
        }
    }
    let _ = fs::remove_file(&temp);
    result
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn parse(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// Folder for tests and portable copies.
fn home() -> Option<PathBuf> {
    env::var_os("MEDIACOMPRESSOR_HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// True for a copy with a folder of its own (tests): it must not touch what belongs to the installed app.
pub fn is_isolated() -> bool {
    home().is_some()
}

/// Settings and logs: `%APPDATA%\MediaCompressor`.
pub fn config_dir() -> PathBuf {
    home().map(|h| h.join("config")).unwrap_or_else(|| base("APPDATA", "Roaming").join(APP_ID))
}

/// The downloaded ffmpeg and caches: `%LOCALAPPDATA%\MediaCompressor`.
pub fn data_dir() -> PathBuf {
    home().map(|h| h.join("data")).unwrap_or_else(|| base("LOCALAPPDATA", "Local").join(APP_ID))
}

/// Where the versions before 1.0 kept a downloaded ffmpeg.
pub fn legacy_data_dir() -> PathBuf {
    home().map(|h| h.join("old")).unwrap_or_else(|| base("LOCALAPPDATA", "Local").join(LEGACY_APP_ID))
}

fn base(var: &str, below: &str) -> PathBuf {
    env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join("AppData").join(below)
    })
}

pub struct Config {
    path: PathBuf,
    values: Map<String, Value>,
    /// The file is damaged and could not be put aside, or cannot be read: it is never overwritten.
    read_only: bool,
}

impl Config {
    /// The app's own file; a first run takes over the settings of the versions before 1.0.
    pub fn open() -> Config {
        let path = config_dir().join("config.json");
        let legacy = base("APPDATA", "Roaming").join(LEGACY_APP_ID).join("config.json");
        Self::load(&path, (!is_isolated()).then_some(legacy.as_path()))
    }

    pub fn load(path: &Path, seed: Option<&Path>) -> Config {
        let mut c = Config { path: path.into(), values: defaults(), read_only: false };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        match fs::read_to_string(path) {
            Ok(text) => match parse(&text) {
                Some(m) => c.adopt(m),
                None => c.recover(),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Some(m) = seed.and_then(|s| fs::read_to_string(s).ok()).and_then(|t| parse(&t)) {
                    c.adopt(m);
                }
                let _ = c.save();
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => c.recover(),
            Err(_) => c.read_only = true,
        }
        c
    }

    fn adopt(&mut self, file: Map<String, Value>) {
        let first_2 = !file.contains_key("quality_mode");
        let said = |k: &str| file.get(k).cloned();
        self.values = defaults();
        let profile = said("profile").and_then(|v| v.as_str().map(|s| if first_2 { profiles::modern(s).to_string() } else { s.to_string() }));
        for (k, v) in file {
            // a null where 1.x never had one is a damaged value; the default stays
            if v.is_null() && self.values.get(&k).is_some_and(|d| !d.is_null()) {
                continue;
            }
            self.values.insert(k, v);
        }
        if let Some(p) = profile {
            self.values.insert("profile".into(), p.clone().into());
            if first_2 {
                match profiles::values(&p) {
                    // 1.x's ready profiles come back with the measured quality; what the user added to them stays
                    Some(mut m) => {
                        for keep in ["image_format", "target_size", "metadata", "remove_audio", "image_quality_auto"] {
                            m.remove(keep);
                        }
                        self.values.extend(m);
                    }
                    // the user's own numbers stay the user's own numbers
                    None => {
                        self.values.insert("quality_mode".into(), "manual".into());
                    }
                }
            }
        }
        for (k, fix) in [("file_type", crate::kinds::Filter::parse as fn(&str) -> _)] {
            let v = self.text(k);
            self.values.insert(k.into(), serde_json::to_value(fix(&v)).unwrap_or_default());
        }
        let t = target::normalize(&self.text("target_size"));
        self.values.insert("target_size".into(), t.into());
    }

    fn recover(&mut self) {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".corrupt-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        if fs::rename(&self.path, self.path.with_file_name(name)).is_err() {
            self.read_only = true;
            return;
        }
        if let Some(m) = fs::read_to_string(with_suffix(&self.path, ".bak")).ok().and_then(|t| parse(&t)) {
            self.adopt(m);
        }
        let _ = self.save();
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn get(&self, key: &str) -> &Value {
        self.values.get(key).unwrap_or(&Value::Null)
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or("").to_string()
    }

    pub fn settings(&self) -> crate::job::Settings {
        crate::job::Settings::from_map(&self.values)
    }

    /// Changes values and saves when something is new; true when it did.
    pub fn set(&mut self, changes: impl IntoIterator<Item = (String, Value)>) -> io::Result<bool> {
        let mut changed = false;
        for (k, v) in changes {
            if self.values.get(&k) != Some(&v) {
                self.values.insert(k, v);
                changed = true;
            }
        }
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    /// Reads the file again (the command line may have written it); true when something changed.
    pub fn reload(&mut self) -> bool {
        let Some(m) = fs::read_to_string(&self.path).ok().and_then(|t| parse(&t)) else { return false };
        let before = self.values.clone();
        self.adopt(m);
        before != self.values
    }

    pub fn save(&self) -> io::Result<()> {
        if self.read_only {
            return Err(io::Error::other("the settings file cannot be read; it is left as it is"));
        }
        let mut out = vec![];
        let format = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut w = serde_json::Serializer::with_formatter(&mut out, format);
        serde::Serialize::serialize(&self.values, &mut w).map_err(io::Error::other)?;
        // the last good file becomes the backup (a damaged one never replaces a good backup)
        if fs::read_to_string(&self.path).is_ok_and(|t| parse(&t).is_some()) {
            let _ = fs::copy(&self.path, with_suffix(&self.path, ".bak"));
        }
        atomic_write(&self.path, &out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{ImageFormat, Level, QualityMode};

    fn dir(name: &str) -> PathBuf {
        let d = env::temp_dir().join(format!("mc-config-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_ready_profile_of_1x_gets_the_measured_quality_and_keeps_the_extras() {
        let d = dir("1x");
        let p = d.join("config.json");
        fs::write(&p, r#"{"profile": "quality", "crf": 20, "image_format": "webp", "target_size": "discord", "x_unknown": 7, "language": null}"#).unwrap();
        let c = Config::load(&p, None);
        let s = c.settings();
        assert_eq!((s.mode, s.level, s.video_edge, s.image_format), (QualityMode::Smart, Level::Max, None, ImageFormat::Webp));
        assert_eq!(s.target_bytes, Some(10_000_000));
        assert_eq!(c.get("x_unknown"), 7);
        assert_eq!(c.text("language"), "auto");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_users_own_numbers_stay_manual() {
        let d = dir("custom");
        let p = d.join("config.json");
        fs::write(&p, r#"{"profile": "custom", "crf": 19, "bitrate": "2000k", "file_type": "Resimler"}"#).unwrap();
        let mut c = Config::load(&p, None);
        let s = c.settings();
        assert_eq!((s.mode, s.crf, s.bitrate_kbps), (QualityMode::Manual, 19, Some(2000)));
        assert_eq!(c.text("file_type"), "images");
        assert!(c.set([("crf".to_string(), json!(22))]).unwrap());
        assert!(!c.set([("crf".to_string(), json!(22))]).unwrap());
        // read again it is a file of 2.0 and nothing is converted a second time
        let c = Config::load(&p, None);
        assert_eq!((c.settings().crf, c.settings().mode), (22, QualityMode::Manual));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_file_is_put_aside_and_the_backup_used() {
        let d = dir("damaged");
        let p = d.join("config.json");
        let mut c = Config::load(&p, None);
        c.set([("accent".to_string(), json!("rose"))]).unwrap();
        c.set([("theme".to_string(), json!("dark"))]).unwrap();
        fs::write(&p, "{ bozuk").unwrap();
        let c = Config::load(&p, None);
        assert_eq!(c.text("accent"), "rose");
        assert!(fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("corrupt")));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_first_run_takes_over_the_old_name() {
        let d = dir("seed");
        let seed = d.join("eski.json");
        fs::write(&seed, r#"{"profile": "whatsapp", "accent": "red"}"#).unwrap();
        let c = Config::load(&d.join("new/config.json"), Some(&seed));
        assert_eq!((c.text("profile"), c.text("accent")), ("balanced".into(), "red".into()));
        assert!(d.join("new/config.json").is_file());
        let _ = fs::remove_dir_all(&d);
    }
}
