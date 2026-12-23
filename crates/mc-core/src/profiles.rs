//! Ready-made settings. A preset is a list of config.json keys with their values: the window, the command line and the
//! user's own presets all use the same keys, so a preset is applied by writing them.
use serde_json::{Map, Value, json};

/// Keys a preset sets. Changing one of them by hand makes the profile "custom".
pub const KEYS: &[&str] = &[
    "quality_mode", "quality_level", "codec", "bitrate", "crf", "video_res", "fps", "audio_bitrate", "remove_audio", "image_res", "image_format",
    "image_quality", "image_quality_auto", "target_size", "metadata", "gif_output", "audio_format",
];

pub const CUSTOM: &str = "custom";
/// The first three are 1.x's; the others say where the file goes.
pub const BUILT_IN: &[&str] = &["balanced", "fast", "quality", "whatsapp", "email", "discord", "instagram", "web", "archive"];

/// Shown name -> longest side in px. "Orijinal" (1.x's word in the file) = as it is.
const NAMED: &[(&str, u32)] = &[("720p", 1280), ("1080p", 1920), ("1440p", 2560), ("2160p", 3840), ("480p", 854)];

/// "1080p" -> 1920, "1284px" -> 1284, "Orijinal" or anything without digits -> None.
pub fn parse_res(text: &str) -> Option<u32> {
    if let Some((_, px)) = NAMED.iter().find(|(n, _)| *n == text) {
        return Some(*px);
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|v| (16..=20_000).contains(v))
}

/// The settings of a built-in preset; None for a name that is not one ("custom" too).
pub fn values(id: &str) -> Option<Map<String, Value>> {
    // every key is said, so that nothing of the preset before it stays
    let mut m = match json!({
        "quality_mode": "smart", "quality_level": "balanced", "codec": "h264", "bitrate": "auto", "crf": 24, "video_res": "1080p", "fps": null,
        "audio_bitrate": "128k", "remove_audio": false, "image_res": "2400px", "image_format": "original", "image_quality": 80,
        "image_quality_auto": true, "target_size": "off", "metadata": "keep", "gif_output": "video", "audio_format": "original",
    }) {
        Value::Object(m) => m,
        _ => unreachable!("an object literal"),
    };
    let own = match id {
        "balanced" => json!({}),
        "fast" => json!({"quality_level": "small", "crf": 26, "image_res": "1920px"}),
        "quality" => json!({"quality_level": "max", "crf": 20, "video_res": "Orijinal", "image_res": "3840px", "image_quality": 90, "audio_bitrate": "192k"}),
        "whatsapp" => json!({"crf": 25, "video_res": "720p", "image_res": "2048px", "image_format": "jpeg", "target_size": "whatsapp", "metadata": "strip_gps"}),
        "email" => json!({"quality_level": "small", "crf": 26, "video_res": "720p", "image_res": "1600px", "image_format": "jpeg", "target_size": "email"}),
        "discord" => json!({"quality_level": "small", "crf": 26, "image_res": "2400px", "target_size": "discord", "metadata": "strip_gps"}),
        "instagram" => json!({"quality_level": "max", "crf": 21, "video_res": "1080p", "fps": 30, "image_res": "1440px", "image_format": "jpeg", "metadata": "strip_gps"}),
        "web" => json!({"crf": 25, "image_res": "1920px", "image_format": "webp", "metadata": "strip_all"}),
        "archive" => json!({"quality_level": "max", "codec": "hevc", "crf": 20, "video_res": "Orijinal", "image_res": "Orijinal", "image_quality": 92, "audio_bitrate": "192k"}),
        _ => return None,
    };
    if let Value::Object(own) = own {
        m.extend(own);
    }
    Some(m)
}

/// Names before 1.0 (their settings were the same as today's two).
pub fn modern(id: &str) -> &str {
    match id {
        "whatsapp" => "balanced",
        "instagram" => "fast",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_read() {
        assert_eq!(parse_res("1080p"), Some(1920));
        assert_eq!(parse_res("1284px"), Some(1284));
        assert_eq!(parse_res("Orijinal"), None);
        assert_eq!(parse_res(""), None);
        assert_eq!(parse_res("3px"), None);
    }

    #[test]
    fn every_preset_says_every_key() {
        for id in BUILT_IN {
            let m = values(id).unwrap();
            assert_eq!(m.len(), KEYS.len(), "{id}");
            assert!(KEYS.iter().all(|k| m.contains_key(*k)), "{id}");
            let s = crate::job::Settings::from_map(&m);
            assert_eq!(s.bitrate_kbps, None, "{id}");
        }
        assert!(values(CUSTOM).is_none());
        // 1.x's three keep their numbers
        assert_eq!(values("quality").unwrap()["crf"], 20);
        assert_eq!(values("fast").unwrap()["image_res"], "1920px");
    }
}
