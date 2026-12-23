//! "Boyut Sınırı": every output is at most this big. 1 MB is counted as 1 000 000 bytes: what a site calls a megabyte is
//! never less.
use crate::job::Codec;

const MB: f64 = 1_000_000.0;
pub const OFF: &str = "off";
/// Discord without Nitro 10 MB; Outlook 20 MB (Gmail takes 25); WhatsApp 64 MB for a video sent as media.
pub const PRESETS: &[(&str, f64)] = &[("discord", 10.0), ("email", 20.0), ("whatsapp", 64.0)];
pub const MIN_MB: f64 = 0.05;
pub const MAX_MB: f64 = 4000.0;

/// The part of the target that is aimed at: rate control and the container need the rest.
const SAFETY: f64 = 0.96;
const RETRY_MARGIN: f64 = 0.95;
/// The first try and two corrections.
pub const MAX_ATTEMPTS: u32 = 3;
/// Below this nothing can be recognised: "the target is too small".
const MIN_VIDEO_KBPS: f64 = 64.0;
const MIN_AUDIO_KBPS: f64 = 48.0;
/// Bits per second (H.264, 30 fps) -> the longest edge that still looks better than a bigger one.
const LADDER: &[(f64, Option<u32>)] = &[(4500.0, None), (2500.0, Some(1920)), (1200.0, Some(1280)), (600.0, Some(854)), (300.0, Some(640)), (0.0, Some(426))];
const HALVE_FPS_BELOW: f64 = 6000.0;

fn efficiency(c: Codec) -> f64 {
    match c {
        Codec::H264 => 1.0,
        Codec::Hevc => 1.4,
        Codec::Av1 => 1.6,
    }
}

/// Bits per pixel and frame above which nobody sees a difference: a short clip is not blown up to fill the target.
fn ceiling_bpp(c: Codec) -> f64 {
    match c {
        Codec::H264 => 0.12,
        Codec::Hevc => 0.085,
        Codec::Av1 => 0.07,
    }
}

/// "7.5mb", "7,5", "500 kb" -> megabytes; None when it is not a size or out of range.
pub fn custom_mb(text: &str) -> Option<f64> {
    let t: String = text.trim().to_lowercase().replace(',', ".").replace(' ', "");
    let digits = t.trim_end_matches(char::is_alphabetic);
    let v: f64 = digits.parse().ok().filter(|v: &f64| v.is_finite())?;
    let v = match &t[digits.len()..] {
        "" | "mb" | "m" => v,
        "kb" | "k" => v / 1000.0,
        _ => return None,
    };
    (MIN_MB..=MAX_MB).contains(&v).then(|| (v * 1000.0).round() / 1000.0)
}

/// The setting as it is stored: "off", a preset's name or "7.5mb".
pub fn normalize(text: &str) -> String {
    let t = text.trim().to_lowercase();
    if PRESETS.iter().any(|(n, _)| *n == t) {
        return t;
    }
    custom_mb(&t).map_or_else(|| OFF.to_string(), |mb| format!("{mb}mb"))
}

pub fn target_bytes(setting: &str) -> Option<u64> {
    let key = normalize(setting);
    let mb = PRESETS.iter().find(|(n, _)| *n == key).map(|(_, mb)| *mb).or_else(|| custom_mb(&key))?;
    Some((mb * MB) as u64)
}

/// "10 MB", "500 KB", "7.5 MB".
pub fn label(bytes: u64) -> String {
    let b = bytes as f64;
    if b < MB { format!("{} KB", (b / 10.0).round() / 100.0) } else { format!("{} MB", (b / 10_000.0).round() / 100.0) }
}

/// What the source is and what the user allows; `width`/`height` as the picture is SHOWN (a phone's upright video).
#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub seconds: f64,
    pub codec: Codec,
    pub size: Option<(u32, u32)>,
    pub fps: Option<f64>,
    pub audio_streams: u32,
    pub audio_kbps: u32,
    /// The longest edge the user allows.
    pub max_edge: Option<u32>,
    pub max_fps: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub video_kbps: u32,
    /// Per audio stream; 0 without sound.
    pub audio_kbps: u32,
    pub max_edge: Option<u32>,
    pub fps: Option<f64>,
}

fn overhead(seconds: f64, fps: f64, audio: u32) -> f64 {
    24_000.0 + seconds * (fps.min(120.0) + 47.0 * audio as f64) * 14.0
}

fn audio_share(per_stream: f64, wanted: u32) -> u32 {
    let most = match per_stream {
        p if p >= 1500.0 => return wanted,
        p if p >= 800.0 => 128,
        p if p >= 400.0 => 96,
        p if p >= 200.0 => 64,
        _ => MIN_AUDIO_KBPS as u32,
    };
    wanted.min(most)
}

/// The encoding that fits; None when the target is too small for this length (see `minimum`).
pub fn plan(target: u64, s: &Source) -> Option<Plan> {
    let seconds = s.seconds.max(0.1);
    let mut fps = s.max_fps;
    let rate = [fps, s.fps, Some(60.0)].into_iter().flatten().fold(f64::MAX, f64::min);
    let rate = if fps.is_none() && s.fps.is_none() { 30.0 } else { rate };
    let bits = (target as f64 - overhead(seconds, rate, s.audio_streams)).max(0.0) * 8.0 * SAFETY;
    let total = bits / seconds / 1000.0;
    let audio = if s.audio_streams > 0 { audio_share(total / s.audio_streams as f64, s.audio_kbps) } else { 0 };
    let mut video = total - (audio * s.audio_streams) as f64;
    if video < MIN_VIDEO_KBPS {
        return None;
    }
    let equivalent = video * efficiency(s.codec);
    let mut current = [fps, s.fps].into_iter().flatten().reduce(f64::min);
    if let Some(c) = current.as_mut().filter(|c| **c > 31.0 && equivalent < HALVE_FPS_BELOW) {
        while *c > 31.0 {
            *c /= 2.0;
        }
        *c = (*c * 1000.0).round() / 1000.0;
        fps = Some(*c);
    }
    let per_30 = equivalent / (current.unwrap_or(30.0) / 30.0).max(1.0);
    let edge = LADDER.iter().find(|(limit, _)| per_30 >= *limit).and_then(|(_, e)| *e);
    let longest = s.size.map(|(w, h)| w.max(h));
    let max_edge = [edge.filter(|e| longest.is_none_or(|l| *e < l)), s.max_edge].into_iter().flatten().min();
    if let Some((w, h)) = s.size {
        let k = max_edge.map_or(1.0, |e| (e as f64 / w.max(h) as f64).min(1.0));
        let pixels = w as f64 * k * h as f64 * k;
        video = video.min((pixels * current.unwrap_or(30.0) * ceiling_bpp(s.codec) / 1000.0).max(MIN_VIDEO_KBPS));
    }
    Some(Plan { video_kbps: video as u32, audio_kbps: audio, max_edge, fps })
}

/// The smallest target this length could fit in.
pub fn minimum(seconds: f64, audio_streams: u32, fps: Option<f64>, audio_kbps: u32) -> u64 {
    let seconds = seconds.max(0.1);
    let kbps = MIN_VIDEO_KBPS + MIN_AUDIO_KBPS.min(audio_kbps as f64) * audio_streams as f64;
    (kbps * 1000.0 * seconds / 8.0 / SAFETY + overhead(seconds, fps.unwrap_or(30.0).min(60.0), audio_streams)).ceil() as u64
}

/// Too big: the next bitrate, by how far it missed.
pub fn next_kbps(kbps: u32, actual: u64, target: u64) -> u32 {
    let k = if actual == 0 { 1.0 } else { target as f64 / actual as f64 };
    (kbps as f64 * k * RETRY_MARGIN) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(seconds: f64) -> Source {
        Source { seconds, codec: Codec::H264, size: Some((1920, 1080)), fps: Some(30.0), audio_streams: 1, audio_kbps: 128, max_edge: None, max_fps: None }
    }

    #[test]
    fn settings_are_read() {
        assert_eq!(normalize("Discord"), "discord");
        assert_eq!(normalize("7,5"), "7.5mb");
        assert_eq!(normalize("500 KB"), "0.5mb");
        for bad in ["0.01", "9999", "abc", "", "5 gb", "nan", "inf", "-3"] {
            assert_eq!(normalize(bad), OFF, "{bad}");
        }
        assert_eq!(target_bytes("email"), Some(20_000_000));
        assert_eq!(target_bytes("off"), None);
        assert_eq!((label(10_000_000), label(500_000), label(7_500_000)), ("10 MB".into(), "500 KB".into(), "7.5 MB".into()));
    }

    #[test]
    fn a_minute_in_ten_megabytes() {
        let p = plan(10_000_000, &src(60.0)).unwrap();
        assert!((1000..1250).contains(&p.video_kbps), "{p:?}");
        assert_eq!((p.audio_kbps, p.max_edge), (128, Some(854)), "~1.1 Mbit/s: 480p");
        // the plan fits, with the sound and the container
        let bytes = (p.video_kbps + p.audio_kbps) as f64 * 1000.0 * 60.0 / 8.0;
        assert!(bytes < 10_000_000.0);
    }

    #[test]
    fn a_short_clip_is_not_blown_up() {
        let p = plan(20_000_000, &src(10.0)).unwrap();
        assert_eq!(p.max_edge, None);
        assert!(p.video_kbps as f64 <= 1920.0 * 1080.0 * 30.0 * 0.12 / 1000.0);
    }

    #[test]
    fn upright_videos_and_60_fps() {
        let p = plan(10_000_000, &Source { size: Some((1080, 1920)), fps: Some(59.94), ..src(60.0) }).unwrap();
        assert_eq!(p.fps, Some(29.97));
        assert_eq!(p.max_edge, Some(854));
    }

    #[test]
    fn too_small_says_the_least_that_works() {
        assert_eq!(plan(1_000_000, &src(600.0)), None);
        let min = minimum(600.0, 1, Some(30.0), 128);
        assert!(plan(min + 1000, &src(600.0)).is_some());
        assert!(plan(min * 9 / 10, &src(600.0)).is_none());
        assert_eq!(next_kbps(1000, 12_000_000, 10_000_000), 791);
    }
}
