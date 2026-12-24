//! "Akıllı Kalite" for videos: a few short pieces are encoded and looked at (SSIMULACRA2), and the number that is just
//! good enough for THIS video is taken. A quiet interview needs a third of what a waterfall needs.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use fast_ssim2::{PixelFormat, PixelView, Ssimulacra2Reference};
use mc_core::job::{Level, Trim};

use crate::command::{self, Decode, Rate, Recipe};
use crate::encoders;
use crate::probe::{Info, Tools, Video};
use crate::proc::{self, Control, Fail};

/// Scores that are aimed at. People watch videos moving: the same look asks for less than in a photo. (1.x's CRF 24 is
/// about 70 on a phone's film.)
pub fn score_of(level: Level) -> f64 {
    match level {
        Level::Small => 50.0,
        Level::Balanced => 65.0,
        Level::Max => 78.0,
    }
}

/// Where the search starts and the ends it keeps to, on libx264's scale: grain that nobody would miss must not cost
/// gigabytes, and a drawing must not become blocks because the score still allows it.
fn span(level: Level) -> (f64, f64, f64) {
    match level {
        Level::Small => (28.0, 21.0, 36.0),
        Level::Balanced => (25.0, 18.0, 33.0),
        Level::Max => (20.0, 14.0, 28.0),
    }
}

/// How the search asks this encoder.
pub fn asking(encoder: &str, number: f64) -> Rate {
    if encoder == "hevc_nvenc" { Rate::Ahead(number) } else { Rate::Quality(number) }
}

/// The start in the encoder's own number (`name` as in the table of `encoders`).
pub fn start(name: &str, level: Level) -> f64 {
    encoders::own_number(name, span(level).0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// The encoder's own number.
    pub number: f64,
    pub score: f64,
    /// Of the picture alone.
    pub kbps: f64,
}

/// The pieces that are looked at: start and length in seconds.
pub fn pieces(seconds: f64, trim: Option<Trim>) -> Vec<(f64, f64)> {
    let (from, long) = trim.map_or((0.0, seconds), |t| (t.start, t.length()));
    if long <= 4.0 {
        return vec![(from, long.max(0.1))];
    }
    let n = ((long / 40.0).ceil() as usize + 2).clamp(3, 6);
    // not the first and the last moments: they are often black
    (0..n).map(|i| (from + long * (i as f64 + 0.5) / n as f64 - 0.5, 1.0)).collect()
}

/// How far from the start the second try lies, on libx264's scale: to the side where most films end.
fn second(level: Level) -> f64 {
    if level == Level::Max { -3.0 } else { 2.0 }
}

/// Frames looked at in one piece.
const FRAMES: usize = 3;
/// Bigger pictures are looked at through a window of this size.
const WINDOW: (u32, u32) = (1920, 1088);

pub struct Sampler<'a> {
    tools: &'a Tools,
    control: &'a Control,
    dir: PathBuf,
    /// The pieces in one file, as the encoder will get them (size, frame rate, pixel format), without loss.
    reference: PathBuf,
    seconds: f64,
    pieces: usize,
    fps: f64,
    /// Looked at once, while the first tries are being encoded.
    frames: OnceLock<Result<Vec<Ssimulacra2Reference>, Fail>>,
    size: (u32, u32),
    /// Comparing takes every core and much memory: one try after the other.
    looking: Mutex<()>,
}

impl Drop for Sampler<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn strings(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

const LONG: Duration = Duration::from_secs(600);

impl<'a> Sampler<'a> {
    pub fn new(tools: &'a Tools, control: &'a Control, r: &Recipe, i: &Info, v: &Video, src: &Path, temp: &Path) -> Result<Sampler<'a>, Fail> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = temp.join(format!("mc-sample-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).map_err(|e| Fail::Start(e.to_string()))?;
        let parts = pieces(i.seconds, r.trim);
        let fps = r.picture.fps.or(v.fps).unwrap_or(30.0);
        let size = r.picture.size.unwrap_or_else(|| {
            let (w, h) = v.shown();
            (w / 2 * 2, h / 2 * 2)
        });
        let s = Sampler { tools, control, reference: dir.join("ref.mkv"), dir, seconds: parts.iter().map(|p| p.1).sum(), pieces: parts.len(), fps, frames: OnceLock::new(), size, looking: Mutex::new(()) };
        s.cut(r, v, src, &parts)?;
        Ok(s)
    }

    fn cut(&self, r: &Recipe, v: &Video, src: &Path, parts: &[(f64, f64)]) -> Result<(), Fail> {
        let mut a = strings(&["-nostdin", "-hide_banner", "-y", "-loglevel", "error"]);
        for (start, long) in parts {
            if r.decode != Decode::Processor {
                a.extend(strings(&["-hwaccel", "cuda"]));
            }
            a.extend(["-ss".into(), format!("{start:.3}"), "-t".into(), format!("{long:.3}"), "-i".into(), src.to_string_lossy().into_owned()]);
        }
        let f = r.picture.filters().join(",");
        let f = if f.is_empty() { "null".to_string() } else { f };
        let mut g: String = (0..parts.len()).map(|n| format!("[{n}:{}]{f},setpts=PTS-STARTPTS[p{n}];", v.index)).collect();
        g += &(0..parts.len()).map(|n| format!("[p{n}]")).collect::<String>();
        g += &format!("concat=n={}:v=1[v]", parts.len());
        a.extend(["-filter_complex".into(), g, "-map".into(), "[v]".into(), "-fps_mode".into(), "vfr".into()]);
        // lossless and quick to read again; more than 8 bits only in FFV1
        let deep = v.depth > 8 && r.picture.format.is_none_or(|p| p.contains("10"));
        a.extend(if deep { strings(&["-c:v", "ffv1", "-level", "3", "-slices", "12", "-g", "1"]) } else { strings(&["-c:v", "libx264", "-preset", "ultrafast", "-qp", "0"]) });
        a.push(self.reference.to_string_lossy().into_owned());
        proc::both(&self.tools.ffmpeg, &a, self.control, LONG).map(|_| ())
    }

    fn window(&self) -> (u32, u32) {
        (self.size.0.min(WINDOW.0) / 2 * 2, self.size.1.min(WINDOW.1) / 2 * 2)
    }

    /// Some frames of a file with the pieces, as RGB.
    fn frames_of(&self, file: &Path) -> Result<Vec<Vec<u8>>, Fail> {
        let (w, h) = self.window();
        // evenly over all pieces, in the middle of each third
        let step = (self.seconds * self.fps / (self.pieces * FRAMES) as f64).max(1.0).floor() as u32;
        let f = format!("select='eq(mod(n\\,{step})\\,{})',crop={w}:{h}", step / 2);
        let a = strings(&["-nostdin", "-hide_banner", "-loglevel", "error", "-i", &file.to_string_lossy(), "-vf", &f, "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]);
        let out = proc::capture(&self.tools.ffmpeg, &a, self.control, LONG)?;
        let one = w as usize * h as usize * 3;
        Ok(out.chunks_exact(one).take(self.pieces * FRAMES + 2).map(<[u8]>::to_vec).collect())
    }

    /// The frames of the reference that the tries are compared with.
    fn originals(&self) -> Result<&[Ssimulacra2Reference], Fail> {
        let look = || {
            let (w, h) = self.window();
            let frames = self.frames_of(&self.reference)?;
            let seen: Vec<Ssimulacra2Reference> = in_parallel(&frames, |_, px| {
                PixelView::new(px, w, h, w as usize * 3, PixelFormat::RGB8_SRGB).ok().and_then(|v| Ssimulacra2Reference::new(&v).ok())
            })
            .into_iter()
            .flatten()
            .collect();
            if seen.is_empty() || seen.len() != frames.len() { Err(Fail::Ffmpeg("no frames to look at".into())) } else { Ok(seen) }
        };
        self.frames.get_or_init(look).as_deref().map_err(Clone::clone)
    }

    /// Encodes the pieces with this number.
    pub fn at(&self, r: &Recipe, number: f64) -> Result<Found, Fail> {
        let (score, kbps) = self.with(&command::encoding(&Recipe { rate: r.rate.with(number), ..r.clone() }))?;
        Ok(Found { number, score, kbps })
    }

    /// Two numbers at once: the pieces are so short that one alone keeps neither the card nor the processor busy. A card
    /// may have no room for one more film: then one of them is enough.
    fn pair(&self, r: &Recipe, a: f64, b: f64) -> Result<Vec<Found>, Fail> {
        let both = std::thread::scope(|s| {
            let other = (a != b).then(|| s.spawn(|| self.at(r, b)));
            s.spawn(|| self.originals().is_ok());
            [Some(self.at(r, a)), other.map(|o| o.join().unwrap_or(Err(Fail::Stopped)))]
        });
        let found: Vec<Found> = both.into_iter().flatten().filter_map(Result::ok).collect();
        if found.is_empty() { Ok(vec![self.at(r, a)?]) } else { Ok(found) }
    }

    /// Encodes the pieces with these arguments: the score and the rate.
    pub fn with(&self, encoding: &[String]) -> Result<(f64, f64), Fail> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let file = self.dir.join(format!("try-{}.mkv", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut a = strings(&["-nostdin", "-hide_banner", "-y", "-loglevel", "error", "-i"]);
        a.push(self.reference.to_string_lossy().into_owned());
        a.extend_from_slice(encoding);
        a.extend(["-an".into(), file.to_string_lossy().into_owned()]);
        proc::both(&self.tools.ffmpeg, &a, self.control, LONG)?;
        let (kbps, frames) = std::thread::scope(|s| {
            let rate = s.spawn(|| self.rate_of(&file));
            let frames = self.frames_of(&file);
            (rate.join().unwrap_or(Err(Fail::Stopped)), frames)
        });
        let _ = std::fs::remove_file(&file);
        let (kbps, frames) = (kbps?, frames?);
        let (w, h) = self.window();
        let originals = self.originals()?;
        let one = self.looking.lock().unwrap_or_else(|e| e.into_inner());
        let mut scores: Vec<f64> = in_parallel(&frames, |n, px| {
            let v = PixelView::new(px, w, h, w as usize * 3, PixelFormat::RGB8_SRGB).ok()?;
            originals.get(n)?.compare(&v).ok()
        })
        .into_iter()
        .flatten()
        .filter(|s| s.is_finite())
        .collect();
        drop(one);
        if scores.is_empty() {
            return Err(Fail::Ffmpeg("no frames to look at".into()));
        }
        scores.sort_by(f64::total_cmp);
        // the worst moments are what is remembered: they count more than their share
        let worst = &scores[..scores.len().div_ceil(4)];
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        Ok((mean(&scores) * 0.6 + mean(worst) * 0.4, kbps))
    }

    /// The rate the whole film will have. Every piece starts with a full picture, a film has one only every few seconds:
    /// counted as they come, short pieces would look far too big.
    fn rate_of(&self, file: &Path) -> Result<f64, Fail> {
        let a = strings(&["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=size,flags", "-of", "csv=p=0", &file.to_string_lossy()]);
        let out = proc::capture(&self.tools.ffprobe, &a, self.control, LONG)?;
        let (mut keys, mut key_bytes, mut rest, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for line in String::from_utf8_lossy(&out).lines() {
            let Some((size, flags)) = line.split_once(',') else { continue };
            let size: f64 = size.trim().parse().unwrap_or(0.0);
            n += 1.0;
            if flags.starts_with('K') {
                keys += 1.0;
                key_bytes += size;
            } else {
                rest += size;
            }
        }
        if n == 0.0 {
            return Err(Fail::Ffmpeg("nothing was encoded".into()));
        }
        let others = (n - keys).max(1.0);
        let key = if keys > 0.0 { key_bytes / keys } else { 0.0 };
        // a full picture about every 250 frames, and at some cuts
        let per_frame = if rest > 0.0 { rest / others + key / 180.0 } else { key };
        Ok(per_frame * self.fps * 8.0 / 1000.0)
    }

    /// The number for this level: two tries at once, and one or two more when neither hits.
    pub fn find(&self, r: &Recipe, level: Level) -> Result<Found, Fail> {
        let name = if r.amf_b { "h264_amf+b" } else { r.encoder };
        let target = score_of(level);
        let top = if r.encoder.starts_with("av1_") { 255.0 } else if r.encoder.contains("av1") { 63.0 } else { 51.0 };
        let (_, low, high) = span(level);
        let (low, high) = (encoders::own_number(name, low), encoders::own_number(name, high));
        let tidy = |n: f64| {
            let n = n.clamp(low, high);
            if encoders::is_whole(r.encoder) { n.round() } else { (n * 2.0).round() / 2.0 }
        };
        // how many points one step of the encoder's number costs, until it is measured
        let mut slope = if top > 200.0 { 0.25 } else { 1.7 };
        let close = 1.2;
        let mut tries: Vec<Found> = vec![];
        let mut n = tidy(start(name, level));
        while tries.len() < 5 {
            let new = if tries.is_empty() { self.pair(r, n, tidy(n + second(level) * top / 51.0))? } else { vec![self.at(r, n)?] };
            for f in &new {
                log::debug!("{} {}: score {:.1}, {:.0} kbit/s", r.encoder, f.number, f.score, f.kbps);
            }
            tries.extend(new);
            if tries.iter().any(|f| (f.score - target).abs() <= close) {
                break;
            }
            // the two tries nearest to the target show the slope here
            let mut near = tries.clone();
            near.sort_by(|a, b| (a.score - target).abs().total_cmp(&(b.score - target).abs()));
            if let [a, b, ..] = near[..]
                && (a.number - b.number).abs() > 0.1 {
                    slope = ((a.score - b.score) / (b.number - a.number)).clamp(slope * 0.4, slope * 2.5);
                }
            let next = tidy(near[0].number + ((near[0].score - target) / slope).clamp(-12.0 * top / 51.0, 12.0 * top / 51.0));
            if tries.iter().any(|t| t.number == next) {
                break;
            }
            n = next;
        }
        // the smallest that is good enough, or else the best
        let good = tries.iter().filter(|t| t.score >= target - close).max_by(|a, b| a.number.total_cmp(&b.number));
        good.or_else(|| tries.iter().max_by(|a, b| a.score.total_cmp(&b.score))).copied().ok_or_else(|| Fail::Ffmpeg("no try".into()))
    }
}

fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut all: Vec<(usize, R)> = std::thread::scope(|s| {
        let work = || {
            let mut mine = vec![];
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(i) else { return mine };
                mine.push((i, f(i, item)));
            }
        };
        let hands: Vec<_> = (0..threads.min(items.len())).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_lie_inside_the_film() {
        for (seconds, trim) in [(3.0, None), (10.0, None), (60.0, None), (7200.0, None), (100.0, Some(Trim { start: 40.0, end: 52.0, total: 100.0 }))] {
            let p = pieces(seconds, trim);
            let (from, to) = trim.map_or((0.0, seconds), |t| (t.start, t.end));
            assert!(p.iter().all(|(s, l)| *s >= from && s + l <= to + 0.001), "{seconds}: {p:?}");
            assert!(p.iter().map(|x| x.1).sum::<f64>() <= 6.0);
            assert!(p.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0));
        }
    }

    #[test]
    fn the_order_is_kept() {
        let v: Vec<usize> = (0..50).collect();
        assert_eq!(in_parallel(&v, |i, x| i * 2 + x), (0..50).map(|x| x * 3).collect::<Vec<_>>());
    }
}
