//! What a file is, by its extension.
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Video,
    Audio,
}

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "jfif", "png", "webp", "heic", "heif", "avif", "jxl", "bmp", "tif", "tiff"];
/// GIFs are moving pictures: they become a video (or an animated WebP), which is a fraction of their size.
pub const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "avi", "m4v", "webm", "wmv", "flv", "mpg", "mpeg", "mts", "m2ts", "ts", "3gp", "gif"];
pub const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "wma", "aif", "aiff"];

/// The extension in lower case, without the dot ("" when there is none).
pub fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn kind_of_ext(ext: &str) -> Option<Kind> {
    if IMAGE_EXTS.contains(&ext) {
        Some(Kind::Image)
    } else if VIDEO_EXTS.contains(&ext) {
        Some(Kind::Video)
    } else if AUDIO_EXTS.contains(&ext) {
        Some(Kind::Audio)
    } else {
        None
    }
}

pub fn kind_of(path: &Path) -> Option<Kind> {
    kind_of_ext(&ext(path))
}

/// Which kinds a job takes ("file_type" in the settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    #[default]
    All,
    Images,
    Videos,
    Audio,
}

impl Filter {
    /// 1.0 stored the Turkish label.
    pub fn parse(value: &str) -> Filter {
        match value {
            "images" | "Resimler" => Filter::Images,
            "videos" | "Videolar" => Filter::Videos,
            "audio" => Filter::Audio,
            _ => Filter::All,
        }
    }

    pub fn takes(self, kind: Kind) -> bool {
        matches!((self, kind), (Filter::All, _) | (Filter::Images, Kind::Image) | (Filter::Videos, Kind::Video) | (Filter::Audio, Kind::Audio))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind_of(Path::new("C:/a/IMG_1.HEIC")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("film.MOV")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("x.gif")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("ses.opus")), Some(Kind::Audio));
        assert_eq!(kind_of(Path::new("not.txt")), None);
        assert_eq!(kind_of(Path::new("adsız")), None);
    }

    #[test]
    fn the_filter_reads_old_labels() {
        assert_eq!(Filter::parse("Resimler"), Filter::Images);
        assert_eq!(Filter::parse("videos"), Filter::Videos);
        assert_eq!(Filter::parse("?"), Filter::All);
        assert!(Filter::All.takes(Kind::Audio) && !Filter::Images.takes(Kind::Video));
    }
}
