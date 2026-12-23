//! What is in a video or sound file, from ffprobe.
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::proc::{self, Control, Fail};

/// The two programs; ffprobe always comes with ffmpeg in every build there is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Hdr {
    Pq,
    Hlg,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Video {
    pub index: u32,
    pub codec: String,
    /// As stored; `shown` turns it.
    pub w: u32,
    pub h: u32,
    pub rotation: i32,
    pub fps: Option<f64>,
    pub pix_fmt: String,
    pub depth: u8,
    pub is_420: bool,
    pub kbps: Option<f64>,
    pub hdr: Option<Hdr>,
    pub interlaced: bool,
    pub transparent: bool,
}

impl Video {
    pub fn turned(&self) -> bool {
        self.rotation.rem_euclid(180) == 90
    }

    /// The size people see.
    pub fn shown(&self) -> (u32, u32) {
        if self.turned() { (self.h, self.w) } else { (self.w, self.h) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Audio {
    pub index: u32,
    pub codec: String,
    pub channels: u32,
    pub kbps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Info {
    pub seconds: f64,
    pub bytes: u64,
    pub video: Option<Video>,
    pub audio: Vec<Audio>,
    /// Subtitle streams: index and codec.
    pub subtitles: Vec<(u32, String)>,
    /// The picture of a song or film.
    pub cover: Option<u32>,
}

impl Info {
    /// The sound of a file with only one picture in it, or none.
    pub fn is_sound(&self) -> bool {
        self.video.is_none() && !self.audio.is_empty()
    }
}

/// "30000/1001", "25" -> frames per second.
fn rate(v: Option<&Value>) -> Option<f64> {
    let t = v?.as_str()?;
    let r = match t.split_once('/') {
        Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok()?,
        None => t.parse().ok()?,
    };
    // some phones write 90000/1 for "it varies"
    (r.is_finite() && r > 0.0 && r <= 1000.0).then_some(r)
}

fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite())
}

/// "yuv420p10le" -> (10, true)
pub fn pixels(fmt: &str) -> (u8, bool) {
    let f = fmt.to_ascii_lowercase();
    let is_420 = ["yuv420", "yuvj420", "yuva420", "nv12", "nv21", "p010", "p012", "p016"].iter().any(|p| f.starts_with(p));
    let base = f.trim_end_matches("le").trim_end_matches("be");
    let depth = if f.starts_with("p0") || f.starts_with("p2") || f.starts_with("p4") {
        base[base.len() - 2..].parse().unwrap_or(10)
    } else {
        ["16", "14", "12", "10", "9"].iter().find(|d| base.ends_with(&format!("p{d}")) || base.ends_with(&format!("gray{d}"))).map_or(8, |d| d.parse().unwrap_or(8))
    };
    (depth, is_420)
}

fn video(s: &Value) -> Option<Video> {
    let pix_fmt = s["pix_fmt"].as_str().unwrap_or("").to_string();
    let (depth, is_420) = pixels(&pix_fmt);
    let side = s["side_data_list"].as_array();
    let turn = side.into_iter().flatten().find_map(|d| number(d.get("rotation"))).or_else(|| number(s["tags"].get("rotate")).map(|r| -r)).unwrap_or(0.0);
    let hdr = match s["color_transfer"].as_str() {
        Some("smpte2084") => Some(Hdr::Pq),
        Some("arib-std-b67") => Some(Hdr::Hlg),
        _ => None,
    };
    Some(Video {
        index: s["index"].as_u64()? as u32,
        codec: s["codec_name"].as_str().unwrap_or("").to_string(),
        w: s["width"].as_u64()? as u32,
        h: s["height"].as_u64()? as u32,
        rotation: (turn.round() as i32).rem_euclid(360),
        fps: rate(s.get("avg_frame_rate")).or_else(|| rate(s.get("r_frame_rate"))),
        depth,
        is_420,
        kbps: number(s.get("bit_rate")).map(|b| b / 1000.0),
        hdr,
        interlaced: matches!(s["field_order"].as_str(), Some("tt" | "bb" | "tb" | "bt")),
        transparent: pix_fmt.contains("yuva") || ["rgba", "bgra", "argb", "abgr", "ya8", "pal8", "gbrap"].iter().any(|a| pix_fmt.starts_with(a)),
        pix_fmt,
    })
    .filter(|v| v.w > 0 && v.h > 0)
}

pub fn read(json: &[u8]) -> Option<Info> {
    let v: Value = serde_json::from_slice(json).ok()?;
    let mut i = Info {
        seconds: number(v["format"].get("duration")).unwrap_or(0.0).max(0.0),
        bytes: number(v["format"].get("size")).unwrap_or(0.0) as u64,
        video: None,
        audio: vec![],
        subtitles: vec![],
        cover: None,
    };
    for s in v["streams"].as_array()? {
        let index = s["index"].as_u64().unwrap_or(0) as u32;
        let codec = s["codec_name"].as_str().unwrap_or("").to_string();
        match s["codec_type"].as_str() {
            Some("video") if s["disposition"]["attached_pic"] == 1 => i.cover = i.cover.or(Some(index)),
            Some("video") if i.video.is_none() => i.video = video(s),
            // a stream nobody can decode ("codec_name" missing) must not stop the rest
            Some("audio") if !codec.is_empty() => i.audio.push(Audio {
                index,
                codec,
                channels: s["channels"].as_u64().unwrap_or(2) as u32,
                kbps: number(s.get("bit_rate")).or_else(|| number(s["tags"].get("BPS"))).map(|b| b / 1000.0),
            }),
            Some("subtitle") => i.subtitles.push((index, codec)),
            _ => {}
        }
        if i.seconds <= 0.0 {
            i.seconds = number(s.get("duration")).unwrap_or(0.0).max(0.0);
        }
    }
    Some(i)
}

pub fn probe(t: &Tools, file: &Path, control: &Control) -> Result<Info, Fail> {
    let args = [
        "-v", "error", "-show_entries",
        "format=duration,size:stream=index,codec_type,codec_name,avg_frame_rate,r_frame_rate,pix_fmt,width,height,bit_rate,duration,channels,color_transfer,field_order:stream_tags=rotate,BPS:stream_disposition=attached_pic:stream_side_data=rotation",
        "-of", "json",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([file.to_string_lossy().into_owned()])
    .collect::<Vec<_>>();
    let (out, said) = proc::both(&t.ffprobe, &args, control, Duration::from_secs(60))?;
    let mut i = read(&out).filter(|i| i.video.is_some() || !i.audio.is_empty()).ok_or_else(|| Fail::Ffmpeg(if said.is_empty() { "no video or sound in it".into() } else { said }))?;
    if i.bytes == 0 {
        i.bytes = file.metadata().map_or(0, |m| m.len());
    }
    Ok(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_formats() {
        assert_eq!(pixels("yuv420p"), (8, true));
        assert_eq!(pixels("yuv420p10le"), (10, true));
        assert_eq!(pixels("p010le"), (10, true));
        assert_eq!(pixels("yuv422p10le"), (10, false));
        assert_eq!(pixels("yuv444p"), (8, false));
        assert_eq!(pixels("nv12"), (8, true));
        assert_eq!(pixels(""), (8, false));
    }

    #[test]
    fn a_phone_video_is_understood() {
        let i = read(
            br#"{"format": {"duration": "12.5", "size": "31000000"}, "streams": [
            {"index": 0, "codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080, "pix_fmt": "yuv420p10le",
             "avg_frame_rate": "30000/1001", "color_transfer": "arib-std-b67", "bit_rate": "19000000",
             "disposition": {"attached_pic": 0}, "side_data_list": [{"rotation": -90}]},
            {"index": 1, "codec_type": "audio", "codec_name": "aac", "channels": 2, "bit_rate": "192000"},
            {"index": 2, "codec_type": "data"}, {"index": 3, "codec_type": "audio"}]}"#,
        )
        .unwrap();
        let v = i.video.unwrap();
        assert_eq!((v.shown(), v.rotation, v.hdr, v.depth), ((1080, 1920), 270, Some(Hdr::Hlg), 10));
        assert_eq!(i.audio.len(), 1, "the one that cannot be decoded is not taken");
    }

    #[test]
    fn a_songs_cover_is_not_a_video() {
        let i = read(
            br#"{"format": {"duration": "200"}, "streams": [{"index": 0, "codec_type": "audio", "codec_name": "mp3"},
            {"index": 1, "codec_type": "video", "codec_name": "mjpeg", "width": 500, "height": 500, "disposition": {"attached_pic": 1}}]}"#,
        )
        .unwrap();
        assert!(i.is_sound());
        assert_eq!(i.cover, Some(1));
    }
}
