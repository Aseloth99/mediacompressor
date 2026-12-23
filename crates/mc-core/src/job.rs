//! What a job does with the files: the settings (config.json's keys), and each file's own exceptions.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{profiles, target};

macro_rules! words {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $w:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        pub enum $name { $($(#[$vm])* #[serde(rename = $w)] $v),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            pub fn word(self) -> &'static str { match self { $($name::$v => $w),+ } }
            /// None for a word that is not one of them.
            pub fn parse(s: &str) -> Option<$name> { match s { $($w => Some($name::$v),)+ _ => None } }
        }
    };
}

words!(Codec { #[default] H264 = "h264", Hevc = "hevc", Av1 = "av1" });
words!(Metadata { #[default] Keep = "keep", StripGps = "strip_gps", StripAll = "strip_all" });
words!(ImageFormat {
    /// The source's own; HEIC, BMP, TIFF and a PNG without transparency become JPEG.
    #[default] Original = "original", Jpeg = "jpeg", Webp = "webp", Avif = "avif", Jxl = "jxl", Png = "png"
});
words!(AudioFormat { #[default] Original = "original", Aac = "aac", Mp3 = "mp3", Opus = "opus" });
words!(
    /// What a moving picture becomes.
    Make { #[default] Video = "video", Audio = "audio", Gif = "gif", Webp = "webp" }
);
words!(
    /// How the quality is chosen: measured for every file ("Akıllı Kalite") or by the numbers the user set.
    QualityMode { #[default] Smart = "smart", Manual = "manual" }
);
words!(Level { Small = "small", #[default] Balanced = "balanced", Max = "max" });
words!(
    /// Where the results go.
    OutputMode { #[default] Folder = "folder", Beside = "beside", Replace = "replace" }
);
words!(
    /// A finished result with that name is already there.
    OnExists { #[default] Skip = "skip", Rename = "rename", Overwrite = "overwrite" }
);
words!(AfterJob { #[default] Nothing = "nothing", Sleep = "sleep", ShutDown = "shutdown" });
words!(Preset {
    Superfast = "superfast", Veryfast = "veryfast", Faster = "faster", Fast = "fast", Medium = "medium", #[default] Slow = "slow", Slower = "slower"
});

/// The part of a video or a sound that is kept, in seconds of the source.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    pub start: f64,
    pub end: f64,
    /// The whole length, when the trim was chosen.
    pub total: f64,
}

impl Trim {
    pub fn length(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    pub fn fraction(&self) -> f64 {
        if self.total > 0.0 { (self.length() / self.total).clamp(0.0, 1.0) } else { 1.0 }
    }

    /// None when it keeps everything (or nothing): then there is nothing to cut.
    pub fn useful(self) -> Option<Trim> {
        let whole = self.start <= 0.05 && self.end >= self.total - 0.05;
        (self.length() >= 0.1 && !whole).then_some(self)
    }
}

/// One file's exceptions (right click); None = the general setting. The inner None of `video_edge`, `image_edge` and
/// `fps` is "the original's".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Overrides {
    #[serde(skip_serializing_if = "Option::is_none", with = "double")]
    pub video_edge: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none", with = "double")]
    pub image_edge: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none", with = "double")]
    pub fps: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_audio: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim: Option<Trim>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub make: Option<Make>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_format: Option<ImageFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

/// `null` in the JSON is a value here ("the original's"), not "nothing said".
mod double {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer, T: Serialize>(v: &Option<Option<T>>, s: S) -> Result<S::Ok, S::Error> {
        v.as_ref().and_then(|v| v.as_ref()).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(d).map(Some)
    }
}

impl Overrides {
    pub fn is_empty(&self) -> bool {
        *self == Overrides::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub mode: QualityMode,
    pub level: Level,
    pub codec: Codec,
    /// A fixed video bitrate in kbit/s; None = by quality.
    pub bitrate_kbps: Option<u32>,
    pub crf: u8,
    pub preset: Preset,
    /// The longest edge of a video (px), so that an upright phone video becomes 1080 wide with "1080p"; None = the original's.
    pub video_edge: Option<u32>,
    pub fps: Option<f64>,
    pub audio_kbps: u32,
    pub remove_audio: bool,
    pub gif_make: Make,
    pub audio_format: AudioFormat,
    /// The longest edge of a photo (px); None = the original's.
    pub image_edge: Option<u32>,
    pub image_format: ImageFormat,
    pub image_quality: u8,
    pub metadata: Metadata,
    pub target_bytes: Option<u64>,
    pub keep_dates: bool,
    pub output: OutputMode,
    pub on_exists: OnExists,
    /// "auto", "cpu" or a graphics card family; mc-video resolves it.
    pub gpu: String,
    /// Videos at the same time; 0 = by the hardware.
    pub parallel_videos: u8,
}

fn text<'a>(m: &'a Map<String, Value>, key: &str) -> &'a str {
    m.get(key).and_then(Value::as_str).unwrap_or("")
}

fn number(m: &Map<String, Value>, key: &str) -> Option<f64> {
    match m.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn flag(m: &Map<String, Value>, key: &str, default: bool) -> bool {
    m.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// "2000k" -> 2000; "auto", "" and 1.0's "otomatik" -> None.
pub fn parse_kbps(text: &str) -> Option<u32> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|v| *v > 0)
}

impl Settings {
    /// From config.json's keys; anything damaged falls back to the default.
    pub fn from_map(m: &Map<String, Value>) -> Settings {
        // 1.x: "image quality automatic" was a switch of its own; the smart mode replaces it, in manual mode it stays
        let manual_auto = flag(m, "image_quality_auto", true);
        let quality = number(m, "image_quality").map_or(80, |v| v.clamp(1.0, 100.0) as u8);
        Settings {
            mode: QualityMode::parse(text(m, "quality_mode")).unwrap_or_default(),
            level: Level::parse(text(m, "quality_level")).unwrap_or_default(),
            codec: Codec::parse(text(m, "codec")).unwrap_or_default(),
            bitrate_kbps: parse_kbps(text(m, "bitrate")),
            crf: number(m, "crf").map_or(24, |v| v.clamp(0.0, 51.0) as u8),
            preset: Preset::parse(text(m, "preset")).unwrap_or_default(),
            video_edge: profiles::parse_res(text(m, "video_res")),
            fps: number(m, "fps").filter(|f| (1.0..=240.0).contains(f)),
            audio_kbps: parse_kbps(text(m, "audio_bitrate")).unwrap_or(128).clamp(24, 512),
            remove_audio: flag(m, "remove_audio", false),
            gif_make: Make::parse(text(m, "gif_output")).filter(|g| *g != Make::Audio).unwrap_or_default(),
            audio_format: AudioFormat::parse(text(m, "audio_format")).unwrap_or_default(),
            image_edge: profiles::parse_res(text(m, "image_res")),
            image_format: ImageFormat::parse(text(m, "image_format")).unwrap_or_default(),
            image_quality: if manual_auto { 0 } else { quality },
            metadata: Metadata::parse(text(m, "metadata")).unwrap_or_default(),
            target_bytes: target::target_bytes(text(m, "target_size")),
            keep_dates: flag(m, "keep_dates", true),
            output: OutputMode::parse(text(m, "output_mode")).unwrap_or_default(),
            on_exists: OnExists::parse(text(m, "on_exists")).unwrap_or_default(),
            gpu: Some(text(m, "gpu_mode")).filter(|g| !g.is_empty()).unwrap_or("auto").to_string(),
            parallel_videos: number(m, "parallel_videos").map_or(0, |v| v.clamp(0.0, 4.0) as u8),
        }
    }

    /// These settings with one file's exceptions.
    pub fn for_file(&self, o: &Overrides) -> Settings {
        let mut s = self.clone();
        if let Some(v) = o.video_edge {
            s.video_edge = v;
        }
        if let Some(v) = o.image_edge {
            s.image_edge = v;
        }
        if let Some(v) = o.fps {
            s.fps = v;
        }
        if let Some(v) = o.remove_audio {
            s.remove_audio = v;
        }
        if let Some(v) = o.image_format {
            s.image_format = v;
        }
        if let Some(v) = o.level {
            (s.mode, s.level) = (QualityMode::Smart, v);
        }
        s
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::from_map(&crate::config::defaults())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn reads_the_settings_of_1x() {
        let s = Settings::from_map(&map(json!({
            "codec": "hevc", "bitrate": "2000k", "crf": 21, "video_res": "1284px", "image_res": "Orijinal", "fps": 30,
            "audio_bitrate": "192k", "image_quality_auto": false, "image_quality": 90, "metadata": "strip_gps", "target_size": "7.5mb",
        })));
        assert_eq!((s.codec, s.bitrate_kbps, s.crf, s.video_edge, s.image_edge), (Codec::Hevc, Some(2000), 21, Some(1284), None));
        assert_eq!((s.fps, s.audio_kbps, s.image_quality, s.metadata, s.target_bytes), (Some(30.0), 192, 90, Metadata::StripGps, Some(7_500_000)));
    }

    #[test]
    fn damaged_values_fall_back() {
        let s = Settings::from_map(&map(json!({"codec": 5, "crf": "x", "bitrate": "otomatik", "fps": -3, "gif_output": "audio", "gpu_mode": ""})));
        assert_eq!((s.codec, s.crf, s.bitrate_kbps, s.fps, s.gif_make), (Codec::H264, 24, None, None, Make::Video));
        assert_eq!(s.gpu, "auto");
    }

    #[test]
    fn exceptions_know_the_original_from_nothing_said() {
        let o: Overrides = serde_json::from_value(json!({"videoEdge": null, "fps": 24})).unwrap();
        assert_eq!((o.video_edge, o.fps, o.image_edge), (Some(None), Some(Some(24.0)), None));
        assert_eq!(serde_json::to_value(&o).unwrap(), json!({"videoEdge": null, "fps": 24.0}));
        let s = Settings { video_edge: Some(1920), ..Settings::default() };
        assert_eq!(s.for_file(&o).video_edge, None);
        assert_eq!(s.for_file(&Overrides::default()), s);
    }

    #[test]
    fn a_trim_that_keeps_everything_is_none() {
        assert_eq!(Trim { start: 0.0, end: 10.0, total: 10.0 }.useful(), None);
        assert_eq!(Trim { start: 3.0, end: 3.0, total: 10.0 }.useful(), None);
        let t = Trim { start: 2.0, end: 7.0, total: 10.0 }.useful().unwrap();
        assert!((t.fraction() - 0.5).abs() < 1e-9);
    }
}
