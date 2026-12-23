//! What the window shows of a film: a picture of it, and a piece before and after ("Karşılaştır").
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::command::{self, Decode};
use crate::encoders;
use crate::job::{Error, Hint, Work};
use crate::probe::{Info, Tools};
use crate::proc::{self, Control, Fail};
use crate::smart;

const LONG: Duration = Duration::from_secs(300);

/// One frame as JPEG, at most `edge` long; turned the way it is shown.
pub fn frame(t: &Tools, control: &Control, src: &Path, seconds: f64, edge: u32) -> Result<Vec<u8>, Fail> {
    let one = |at: f64| {
        let a: Vec<String> = [
            "-nostdin", "-hide_banner", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-i", &src.to_string_lossy(), "-map", "0:v:0", "-frames:v", "1", "-vf",
            &format!("scale='min({edge},iw)':'min({edge},ih)':force_original_aspect_ratio=decrease:flags=area"), "-c:v", "mjpeg", "-q:v", "4", "-pix_fmt", "yuvj420p", "-f", "image2pipe", "-",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        proc::capture(&t.ffmpeg, &a, control, Duration::from_secs(30))
    };
    match one(seconds) {
        // behind the end there is nothing: the first one then
        Ok(v) if v.is_empty() && seconds > 0.0 => one(0.0),
        r => r,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Piece {
    /// Both play in the window and have the same size and frames.
    pub before: PathBuf,
    pub after: PathBuf,
    pub start: f64,
    pub seconds: f64,
    pub hint: Hint,
    /// Of the whole result.
    pub bytes: u64,
}

/// The window plays no HEVC everywhere: both are shown as H.264 with next to nothing lost.
fn playable(edge: (u32, u32)) -> Vec<String> {
    let (w, h) = edge;
    ["-vf", &format!("scale={w}:{h}:flags=bicubic,format=yuv420p"), "-c:v", "libx264", "-preset", "veryfast", "-crf", "9", "-g", "15", "-movflags", "+faststart", "-an"].map(String::from).into()
}

impl Work<'_> {
    /// A piece of the film with the settings of this job.
    pub fn piece(&self, src: &Path, i: &Info, at: f64, seconds: f64, hint: Option<Hint>, dir: &Path) -> Result<Piece, Error> {
        let v = i.video.as_ref().ok_or_else(|| Error::Failed("no picture".into()))?;
        let family = self.families().into_iter().find(|f| self.encoders.encoder(*f, self.settings.codec).is_some());
        let (family, encoder) = family.and_then(|f| Some((f, self.encoders.encoder(f, self.settings.codec)?))).ok_or_else(|| Error::Failed("no encoder".into()))?;
        let ext = command::result_ext(&mc_core::kinds::ext(src), self.settings.codec);
        let t = self.plan(encoder, family, src, i, v, ext, hint, true)?;
        let hint = t.hint.unwrap_or(Hint { encoder, number: encoders::own_number(encoder, self.settings.crf as f64), kbps: 0.0, score: 0.0 });
        let r = t.recipe;
        std::fs::create_dir_all(dir).map_err(|e| Error::Failed(e.to_string()))?;
        let seconds = seconds.min(i.seconds).max(0.2);
        let start = at.clamp(0.0, (i.seconds - seconds).max(0.0));
        let tools = self.encoders.tools();
        let input = |a: &mut Vec<String>| {
            if r.decode != Decode::Processor {
                a.extend(["-hwaccel".into(), "cuda".into()]);
            }
            a.extend(["-ss".into(), format!("{start:.3}"), "-t".into(), format!("{seconds:.3}"), "-i".into(), src.to_string_lossy().into_owned(), "-map".into(), format!("0:{}", v.index)]);
        };
        let quiet = || -> Vec<String> { ["-nostdin", "-hide_banner", "-y", "-loglevel", "error"].map(String::from).into() };
        let name = |s: &std::ffi::OsStr| dir.join(s).to_string_lossy().into_owned();
        // the size both are shown in: the original's, as far as a window needs it
        let shown = command::fitted(v, Some(1920)).unwrap_or_else(|| (v.shown().0 / 2 * 2, v.shown().1 / 2 * 2));
        let (small, before, after) = (name("piece.mkv".as_ref()), name("before.mp4".as_ref()), name("after.mp4".as_ref()));

        let mut a = quiet();
        input(&mut a);
        let f = r.picture.filters().join(",");
        if !f.is_empty() {
            a.extend(["-vf".into(), f]);
        }
        a.extend(command::encoding(&r));
        a.extend(["-an".into(), small.clone()]);
        proc::both(&tools.ffmpeg, &a, self.control, LONG)?;

        let mut a = quiet();
        a.extend(["-i".into(), small.clone()]);
        a.extend(playable(shown));
        a.push(after.clone());
        proc::both(&tools.ffmpeg, &a, self.control, LONG)?;

        // the original with the same frames and colours, but its own sharpness
        let mut a = quiet();
        input(&mut a);
        let plain = command::Picture { size: None, crop: false, format: None, ..r.picture.clone() }.filters().join(",");
        let mut p = playable(shown);
        if !plain.is_empty() {
            p[1] = format!("{plain},{}", p[1]);
        }
        a.extend(p);
        a.push(before.clone());
        proc::both(&tools.ffmpeg, &a, self.control, LONG)?;
        let _ = std::fs::remove_file(&small);
        Ok(Piece { before: before.into(), after: after.into(), start, seconds, hint, bytes: t.guess.unwrap_or(0.0) as u64 })
    }
}

/// The moments a strip of small pictures shows.
pub fn moments(seconds: f64, n: usize) -> Vec<f64> {
    (0..n).map(|k| seconds * (k as f64 + 0.5) / n as f64).collect()
}

/// Where to look first: the piece in the middle is seldom black.
pub fn first_look(seconds: f64) -> f64 {
    smart::pieces(seconds, None).get(1).map_or(0.0, |p| p.0)
}
