//! Short moving pictures: a film (or a GIF) as GIF or animated WebP.
use std::path::Path;

use mc_core::job::{Level, Make, QualityMode, Settings, Trim};

use crate::command;
use crate::job::{Error, Phase, Progress};
use crate::probe::{Info, Tools, Video};
use crate::proc::{self, Control};

/// What nobody said otherwise for: messages and pages show them small.
const EDGE: u32 = 640;
const FPS: f64 = 15.0;
const WEBP_FPS: f64 = 20.0;
/// Longer ones are no pictures any more: a minute of GIF is a hundred megabytes.
pub const LONGEST: f64 = 60.0;

/// What the user chose for this very file; the general size and speed are meant for films.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Wish {
    pub edge: Option<Option<u32>>,
    pub fps: Option<Option<f64>>,
}

fn shape(v: &Video, wish: Wish, make: Make) -> (Option<(u32, u32)>, Option<f64>) {
    // a GIF keeps its size and speed; a film is brought to a picture's
    let gif = v.codec == "gif";
    let edge = wish.edge.unwrap_or((!gif).then_some(EDGE));
    let fps = wish.fps.unwrap_or((!gif).then_some(if make == Make::Gif { FPS } else { WEBP_FPS }));
    (command::fitted(v, edge), command::slower(fps, v.fps))
}

fn webp_quality(s: &Settings) -> u32 {
    match (s.mode, s.level) {
        (QualityMode::Smart, Level::Small) => 45,
        (QualityMode::Smart, Level::Balanced) => 65,
        (QualityMode::Smart, Level::Max) => 85,
        // CRF 18 -> 85, 24 -> 67, 30 -> 49
        (QualityMode::Manual, _) => (139 - s.crf as i32 * 3).clamp(10, 95) as u32,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn args(i: &Info, v: &Video, s: &Settings, wish: Wish, make: Make, trim: Option<Trim>, src: &Path, dst: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"].map(String::from).into();
    let (from, long) = trim.map_or((0.0, i.seconds), |t| (t.start, t.length()));
    if trim.is_some() || long > LONGEST {
        a.extend(["-ss".into(), format!("{from:.3}"), "-t".into(), format!("{:.3}", long.min(LONGEST))]);
    }
    a.extend(["-i".into(), src.to_string_lossy().into_owned()]);
    let (size, fps) = shape(v, wish, make);
    let mut f = vec![];
    if let Some(r) = fps {
        f.push(format!("fps={r}"));
    }
    if let Some((w, h)) = size {
        f.push(format!("scale={w}:{h}:flags=lanczos"));
    }
    if make == Make::Gif {
        // 256 colours chosen from this film (from what moves), and only the part that changed is stored again
        f.push("split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle".into());
    }
    let graph = format!("[0:{}]{}[out]", v.index, if f.is_empty() { "null".to_string() } else { f.join(",") });
    a.extend(["-filter_complex".into(), graph, "-map".into(), "[out]".into(), "-an".into()]);
    if make == Make::Webp {
        a.extend(["-c:v".into(), "libwebp_anim".into(), "-quality".into(), webp_quality(s).to_string(), "-compression_level".into(), "4".into()]);
    }
    a.extend(["-loop".into(), "0".into()]);
    a.extend(command::metadata(s.metadata));
    a.push(dst.to_string_lossy().into_owned());
    a
}

/// Writes `part`; None = a GIF that did not get smaller.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn make(t: &Tools, control: &Control, i: &Info, s: &Settings, mut wish: Wish, make: Make, trim: Option<Trim>, src: &Path, part: &Path, tell: &mut dyn FnMut(Progress)) -> Result<Option<(u64, Option<(u32, u32)>)>, Error> {
    let v = i.video.as_ref().ok_or_else(|| Error::Failed("no picture".into()))?;
    let seconds = trim.map_or(i.seconds, |t| t.length()).min(LONGEST);
    let mut again = false;
    loop {
        let done = proc::run(&t.ffmpeg, &args(i, v, s, wish, make, trim, src, part), control, &mut |n| {
            let done = if seconds > 0.0 { (n.seconds / seconds).clamp(0.0, 1.0) } else { 0.0 };
            tell(Progress { phase: if again { Phase::Again } else { Phase::Encode }, done, speed: n.speed });
            true
        });
        if let Err(e) = done {
            let _ = std::fs::remove_file(part);
            return Err(e.into());
        }
        let size = part.metadata().map_or(0, |m| m.len());
        let (w, h) = shape(v, wish, make).0.unwrap_or(v.shown());
        if let Some(limit) = s.target_bytes.filter(|l| size > *l) {
            // the bytes follow the area
            let edge = (w.max(h) as f64 * (limit as f64 / size as f64).sqrt() * 0.95) as u32;
            if edge < 96 {
                let _ = std::fs::remove_file(part);
                return Err(Error::LimitMissed { bytes: size });
            }
            (wish.edge, again) = (Some(Some(edge)), true);
            continue;
        }
        if v.codec == "gif" && make == Make::Webp && trim.is_none() && size >= i.bytes {
            let _ = std::fs::remove_file(part);
            return Ok(None);
        }
        return Ok(Some((size, shape(v, wish, make).0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> (Info, Video) {
        let v = Video {
            index: 0, codec: "h264".into(), w: 1920, h: 1080, rotation: 0, fps: Some(30.0), pix_fmt: "yuv420p".into(), depth: 8, is_420: true, kbps: None, hdr: None,
            interlaced: false, transparent: false,
        };
        (Info { seconds: 5.0, bytes: 1, video: Some(v.clone()), audio: vec![], subtitles: vec![], cover: None }, v)
    }

    #[test]
    fn a_film_becomes_a_small_picture_and_a_gif_keeps_its_size() {
        let (i, v) = film();
        let s = Settings::default();
        let a = args(&i, &v, &s, Wish::default(), Make::Gif, None, Path::new("a.mp4"), Path::new("b.gif")).join(" ");
        assert!(a.contains("fps=15,scale=640:360") && a.contains("palettegen"), "{a}");
        let g = Video { codec: "gif".into(), ..v };
        let a = args(&i, &g, &s, Wish::default(), Make::Webp, None, Path::new("a.gif"), Path::new("b.webp")).join(" ");
        assert!(!a.contains("scale=") && !a.contains("fps=") && a.contains("libwebp_anim"), "{a}");
    }
}
