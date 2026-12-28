//! What a file is, by its extension; the one exception is TypeScript, which carries the endings of two film formats.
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
    let ext = ext(path);
    kind_of_ext(&ext).filter(|_| !matches!(ext.as_str(), "ts" | "mts") || !is_source_text(path))
}

/// TypeScript carries two endings of films (`.ts`, `.mts`). Such a film is binary from its first packet on, source text never is.
/// A file that lies only in the cloud is not fetched for this: its name decides.
fn is_source_text(path: &Path) -> bool {
    use std::{io::Read, os::windows::fs::MetadataExt};
    const CLOUD: u32 = 0x1000 | 0x4_0000 | 0x40_0000; // OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS
    if !path.metadata().is_ok_and(|m| m.is_file() && m.file_attributes() & CLOUD == 0) {
        return false;
    }
    let mut head = [0u8; 512];
    let Ok(n) = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)) else { return false };
    head[..n].iter().all(|b| *b >= b' ' || matches!(b, b'\t' | b'\n' | b'\r' | 0x0c))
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
    fn typescript_is_not_a_film() {
        let d = std::env::temp_dir().join(format!("mc-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let put = |name: &str, what: &[u8]| {
            std::fs::write(d.join(name), what).unwrap();
            d.join(name)
        };
        // the first packet of a transport stream: sync byte, header, program table, stuffing
        let packet: Vec<u8> = [0x47, 0x40, 0x00, 0x10, 0x00].into_iter().chain([0xff; 183]).collect();
        assert_eq!(kind_of(&put("app.ts", "/** Ölçüm */\r\nexport const a = 1;\n".as_bytes())), None);
        assert_eq!(kind_of(&put("page.MTS", b"export {};\n")), None);
        assert_eq!(kind_of(&put("empty.ts", b"")), None);
        assert_eq!(kind_of(&put("rec.ts", &packet)), Some(Kind::Video));
        assert_eq!(kind_of(&put("cam.m2ts", b"text")), Some(Kind::Video), "only the endings that TypeScript uses are looked into");
        assert_eq!(kind_of(&d.join("not there.ts")), Some(Kind::Video));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_filter_reads_old_labels() {
        assert_eq!(Filter::parse("Resimler"), Filter::Images);
        assert_eq!(Filter::parse("videos"), Filter::Videos);
        assert_eq!(Filter::parse("?"), Filter::All);
        assert!(Filter::All.takes(Kind::Audio) && !Filter::Images.takes(Kind::Video));
    }
}
