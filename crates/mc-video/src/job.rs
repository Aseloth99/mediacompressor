//! One video, from the source to the finished file: look, choose, encode, check.
use std::path::{Path, PathBuf};

use mc_core::job::{Codec, Metadata, QualityMode, Settings, Trim};
use mc_core::target;
use serde::Serialize;

use crate::command::{self, Decode, Picture, Rate, Recipe, Sound};
use crate::encoders::{self, Encoders, Family};
use crate::probe::{Info, Video};
use crate::proc::{self, Control, Fail};
use crate::smart::{self, Sampler};

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Stopped,
    /// ffmpeg's own words.
    Failed(String),
    /// Not even the smallest picture fits; this many bytes would do.
    LimitTooSmall { least: u64 },
    /// It stayed bigger than the limit; the smallest try.
    LimitMissed { bytes: u64 },
    /// The length is unknown, so no rate can be reckoned.
    NoLength,
}

impl From<Fail> for Error {
    fn from(f: Fail) -> Error {
        match f {
            Fail::Stopped => Error::Stopped,
            f => Error::Failed(f.to_string()),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Note {
    /// The graphics card could not do this one; the processor did.
    OnProcessor,
    /// HDR was turned into ordinary colours, because H.264 has none.
    ToneMapped,
    /// Its colours look pale: this ffmpeg cannot turn HDR.
    HdrPale,
    /// Nothing was encoded again; only the notes or the sound went.
    Repacked,
    /// The picture was made smaller to stay under the limit.
    Reduced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Pieces are encoded and looked at.
    Look,
    Encode,
    /// Another round for the size limit.
    Again,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub phase: Phase,
    /// Of the whole work on this file.
    pub done: f64,
    pub speed: Option<f64>,
}

/// What looking at the pieces told; it can be kept and given to the job later.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Hint {
    pub encoder: &'static str,
    pub number: f64,
    pub kbps: f64,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    pub bytes: u64,
    /// It would not get smaller.
    pub keep: bool,
    pub size: Option<(u32, u32)>,
    pub hint: Option<Hint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub bytes: u64,
    /// "H.264 (NVIDIA)" is made of these.
    pub codec: Codec,
    pub family: Family,
    pub size: Option<(u32, u32)>,
    pub score: Option<f64>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Made(Made),
    /// Any result would be as big as the file: it stays what it is.
    Kept,
}

pub struct Work<'a> {
    pub encoders: &'a Encoders,
    /// What to encode with; the processor takes over when it fails.
    pub family: Family,
    /// This file's own settings (`Settings::for_file`).
    pub settings: &'a Settings,
    pub trim: Option<Trim>,
    pub control: &'a Control,
    /// Where the pieces go.
    pub temp: &'a Path,
}

/// A result has to save at least this much to be worth a generation of quality.
const WORTH: f64 = 0.97;
/// Pieces say the size of the film within some percent; keeping a file unseen needs more than that.
const SURE: f64 = 1.06;
const FIRST_PASS: f64 = 0.3;

pub(crate) struct Try {
    pub recipe: Recipe,
    codec: Codec,
    pub hint: Option<Hint>,
    /// Bytes of the whole result.
    pub guess: Option<f64>,
}

type Tell<'t> = &'t mut dyn FnMut(Progress);

impl Work<'_> {
    fn seconds(&self, i: &Info) -> f64 {
        self.trim.map_or(i.seconds, |t| t.length())
    }

    pub(crate) fn families(&self) -> Vec<Family> {
        if self.family == Family::Cpu { vec![Family::Cpu] } else { vec![self.family, Family::Cpu] }
    }

    fn recipe(&self, encoder: &'static str, family: Family, i: &Info, v: &Video, ext: &str) -> Recipe {
        let s = self.settings;
        let can_map = v.hdr.is_some() && self.encoders.has_filter("zscale") && self.encoders.has_filter("tonemap");
        let picture = Picture::plan(v, encoder, s.video_edge, s.fps, can_map);
        let cuda = family == Family::Nvenc && self.encoders.decoding(&v.codec) && self.encoders.cuda();
        Recipe {
            encoder,
            family,
            decode: command::decoding(family, v, &picture, cuda),
            rate: Rate::Quality(encoders::own_number(encoder, s.crf as f64)),
            preset: s.preset,
            amf_b: encoder == "h264_amf" && self.encoders.amf_b_frames(),
            picture,
            sound: command::sounds(i, ext, s.audio_kbps, s.remove_audio, self.trim.is_some()),
            metadata: s.metadata,
            trim: self.trim,
        }
    }

    /// The bytes everything but the picture needs.
    fn rest(&self, r: &Recipe, i: &Info) -> f64 {
        let kbps: f64 = r.sound.iter().zip(&i.audio).map(|(s, a)| match s {
            Sound::None => 0.0,
            Sound::Copy => a.kbps.unwrap_or(self.settings.audio_kbps as f64),
            Sound::Aac { kbps } => *kbps as f64,
        }).sum();
        let fps = r.picture.fps.or(i.video.as_ref().and_then(|v| v.fps)).unwrap_or(30.0);
        self.seconds(i) * (kbps * 125.0 + fps * 12.0) + 4000.0
    }

    /// Looks at pieces of the video and says how it will be encoded and how big it gets. With the user's own numbers the
    /// pieces are only for the size: `look` = false leaves them out.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn plan(&self, encoder: &'static str, family: Family, src: &Path, i: &Info, v: &Video, ext: &str, hint: Option<Hint>, look: bool) -> Result<Try, Fail> {
        let s = self.settings;
        let mut t = Try { recipe: self.recipe(encoder, family, i, v, ext), codec: s.codec, hint: None, guess: None };
        if let Some(k) = s.bitrate_kbps {
            t.recipe.rate = Rate::Kbps(k);
            t.guess = Some(k as f64 * 125.0 * self.seconds(i) + self.rest(&t.recipe, i));
            return Ok(t);
        }
        let name = if t.recipe.amf_b { "h264_amf+b" } else { encoder };
        let by_hand = encoders::own_number(name, s.crf as f64);
        t.recipe.rate = if s.mode == QualityMode::Smart { smart::asking(encoder, smart::start(name, s.level)) } else { Rate::Quality(by_hand) };
        if !look && s.mode == QualityMode::Manual {
            return Ok(t);
        }
        let known = hint.filter(|h| h.encoder == encoder);
        let found = match known {
            Some(h) => Ok(smart::Found { number: h.number, kbps: h.kbps, score: h.score }),
            None if self.seconds(i) <= 0.0 => return Ok(t),
            None => Sampler::new(self.encoders.tools(), self.control, &t.recipe, i, v, src, self.temp)
                .and_then(|p| if s.mode == QualityMode::Smart { p.find(&t.recipe, s.level) } else { p.at(&t.recipe, by_hand) }),
        };
        match found {
            Ok(f) => {
                t.recipe.rate = t.recipe.rate.with(f.number);
                t.hint = Some(Hint { encoder, number: f.number, kbps: f.kbps, score: f.score });
                t.guess = Some(f.kbps * 125.0 * self.seconds(i) + self.rest(&t.recipe, i));
            }
            Err(Fail::Stopped) => return Err(Fail::Stopped),
            // a file that cannot be cut into pieces can still be encoded with the usual number
            Err(e) => log::warn!("no pieces of {}: {e}", src.display()),
        }
        Ok(t)
    }

    /// Only the notes, the place or the sound have to go.
    fn wants_repack(&self, i: &Info) -> bool {
        self.trim.is_none() && (self.settings.metadata != Metadata::Keep || (self.settings.remove_audio && !i.audio.is_empty()))
    }

    /// The size this file will have, without encoding it.
    pub fn estimate(&self, src: &Path, i: &Info) -> Result<Estimate, Error> {
        let v = i.video.as_ref().ok_or_else(|| Error::Failed("no picture".into()))?;
        let ext = command::result_ext(&mc_core::kinds::ext(src), self.settings.codec);
        let mut last = Error::Failed("no encoder".into());
        for family in self.families() {
            let Some(encoder) = self.encoders.encoder(family, self.settings.codec) else { continue };
            match self.plan(encoder, family, src, i, v, ext, None, true) {
                Ok(t) => {
                    let Some(guess) = t.guess else { return Err(Error::NoLength) };
                    let mut bytes = guess;
                    if let Some(limit) = self.settings.target_bytes.filter(|l| bytes > *l as f64) {
                        bytes = limit as f64 * 0.97;
                    }
                    let keep = self.trim.is_none() && bytes > i.bytes as f64 * WORTH;
                    let size = t.recipe.picture.size;
                    return Ok(Estimate { bytes: if keep { i.bytes } else { bytes as u64 }, keep, size, hint: t.hint });
                }
                Err(Fail::Stopped) => return Err(Error::Stopped),
                Err(e) => last = e.into(),
            }
        }
        Err(last)
    }

    /// Encodes into `part` (its extension is the result's).
    pub fn video(&self, src: &Path, i: &Info, part: &Path, hint: Option<Hint>, tell: Tell) -> Result<End, Error> {
        let v = i.video.as_ref().ok_or_else(|| Error::Failed("no picture".into()))?;
        let mut last = Error::Failed("no encoder".into());
        let mut failed = None;
        for family in self.families() {
            let Some(encoder) = self.encoders.encoder(family, self.settings.codec) else { continue };
            match self.with(encoder, family, src, i, v, part, hint, tell) {
                Ok(mut end) => {
                    if let Some(f) = failed {
                        // the file is fine, the card was not
                        self.encoders.report(f, true);
                    } else {
                        self.encoders.report(encoder, false);
                    }
                    if let End::Made(m) = &mut end
                        && self.family != Family::Cpu && m.family == Family::Cpu {
                            m.notes.push(Note::OnProcessor);
                        }
                    return Ok(end);
                }
                Err(Error::Failed(e)) => {
                    log::warn!("{encoder} on {}: {e}", src.display());
                    let _ = std::fs::remove_file(part);
                    failed = Some(encoder);
                    // what the first encoder said is about the file as often as about the card: the last word counts
                    last = Error::Failed(e);
                }
                Err(e) => {
                    let _ = std::fs::remove_file(part);
                    return Err(e);
                }
            }
        }
        Err(last)
    }

    #[allow(clippy::too_many_arguments)]
    fn with(&self, encoder: &'static str, family: Family, src: &Path, i: &Info, v: &Video, part: &Path, hint: Option<Hint>, tell: Tell) -> Result<End, Error> {
        tell(Progress { phase: Phase::Look, done: 0.0, speed: None });
        let ext = mc_core::kinds::ext(part);
        let mut t = self.plan(encoder, family, src, i, v, &ext, hint, self.settings.target_bytes.is_some())?;
        let whole = i.bytes as f64;
        // a cut has no original to go back to
        let must = self.trim.is_some();
        let limit = self.settings.target_bytes;
        if !must && t.guess.is_some_and(|g| g > whole * SURE) && limit.is_none_or(|l| i.bytes <= l) {
            return self.keep(src, i, part, tell);
        }
        let mut notes = vec![];
        if t.recipe.picture.tone_map.is_some() {
            notes.push(Note::ToneMapped);
        } else if v.hdr.is_some() && encoder.contains("264") {
            notes.push(Note::HdrPale);
        }
        let most = match (limit, must) {
            (Some(l), true) => Some(l as f64),
            (Some(l), false) => Some((l as f64).min(whole)),
            (None, false) => Some(whole),
            (None, true) => None,
        };
        // the pieces already say that it will not fit: no hour is lost on finding out
        let mut fits = limit.is_none_or(|l| t.guess.is_none_or(|g| g <= l as f64 * 1.02));
        if fits {
            match self.encode(&mut t.recipe, src, i, part, None, most, (0.0, 1.0), Phase::Encode, tell) {
                Ok(()) => fits = limit.is_none_or(|l| size_of(part) <= l),
                Err(Fail::Ffmpeg(e)) if e == proc::ENDED => {
                    let _ = std::fs::remove_file(part);
                    if limit.is_none_or(|l| i.bytes <= l) {
                        return self.keep(src, i, part, tell);
                    }
                    fits = false;
                }
                Err(e) => return Err(e.into()),
            }
        }
        if !fits {
            self.fit(&mut t, limit.unwrap_or(0), src, i, v, part, tell)?;
            if t.recipe.picture.size.is_some() && t.recipe.picture.size != command::fitted(v, self.settings.video_edge) {
                notes.push(Note::Reduced);
            }
        }
        let bytes = size_of(part);
        if bytes == 0 {
            return Err(Error::Failed("ffmpeg wrote nothing".into()));
        }
        if !must && bytes as f64 > whole * WORTH && limit.is_none_or(|l| i.bytes <= l) {
            let _ = std::fs::remove_file(part);
            return self.keep(src, i, part, tell);
        }
        let score = t.hint.filter(|_| fits).map(|h| h.score);
        Ok(End::Made(Made { bytes, codec: t.codec, family, size: t.recipe.picture.size, score, notes }))
    }

    /// Encoding does not pay. When something has to leave the file, it leaves without a loss.
    fn keep(&self, src: &Path, i: &Info, part: &Path, tell: Tell) -> Result<End, Error> {
        if !self.wants_repack(i) {
            return Ok(End::Kept);
        }
        // the container stays the source's; the caller's name may have another one
        let ext = mc_core::kinds::ext(src);
        let out = part.with_extension(&ext);
        let Some(args) = command::repack(i, self.settings.metadata, self.settings.remove_audio, src, &out) else { return Ok(End::Kept) };
        if let Err(e) = self.run(&args, i.seconds, (0.0, 1.0), None, Phase::Encode, tell) {
            let _ = std::fs::remove_file(&out);
            return match e {
                Fail::Stopped => Err(Error::Stopped),
                e => {
                    log::warn!("repacking {}: {e}", src.display());
                    Ok(End::Kept)
                }
            };
        }
        Ok(End::Made(Made { bytes: size_of(&out), codec: self.settings.codec, family: Family::Cpu, size: None, score: None, notes: vec![Note::Repacked] }))
    }

    fn run(&self, args: &[String], seconds: f64, span: (f64, f64), most: Option<f64>, phase: Phase, tell: Tell) -> Result<(), Fail> {
        proc::run(&self.encoders.tools().ffmpeg, args, self.control, &mut |t| {
            let part = if seconds > 0.0 { (t.seconds / seconds).clamp(0.0, 1.0) } else { 0.0 };
            tell(Progress { phase, done: span.0 + (span.1 - span.0) * part, speed: t.speed });
            // the reckoning is high at the start (what is written runs ahead of what is counted)
            most.is_none_or(|m| part < 0.08 || part >= 1.0 || t.bytes as f64 / part <= m * (1.08 + 0.3 / part))
        })
        .map(|_| ())
    }

    /// One encoding; when decoding on the card is what fails, once more without it.
    #[allow(clippy::too_many_arguments)]
    fn encode(&self, r: &mut Recipe, src: &Path, i: &Info, part: &Path, pass: command::Pass, most: Option<f64>, span: (f64, f64), phase: Phase, tell: Tell) -> Result<(), Fail> {
        let args = command::encode(r, i, src, part, pass);
        let e = match self.run(&args, self.seconds(i), span, most, phase, tell) {
            Err(Fail::Ffmpeg(e)) if r.decode != Decode::Processor && e != proc::ENDED => e,
            other => return other,
        };
        log::info!("decoding on the card failed ({e}); once more on the processor");
        r.decode = Decode::Processor;
        self.run(&command::encode(r, i, src, part, pass), self.seconds(i), span, most, phase, tell)?;
        if let Some(v) = &i.video {
            self.encoders.decoding_failed(&v.codec);
        }
        Ok(())
    }

    /// The best picture under the limit.
    #[allow(clippy::too_many_arguments)]
    fn fit(&self, t: &mut Try, limit: u64, src: &Path, i: &Info, v: &Video, part: &Path, tell: Tell) -> Result<(), Error> {
        let (s, seconds) = (self.settings, self.seconds(i));
        if seconds <= 0.0 {
            return Err(Error::NoLength);
        }
        let streams = t.recipe.sound.len() as u32;
        let source = target::Source {
            seconds, codec: s.codec, size: Some(v.shown()), fps: v.fps, audio_streams: streams, audio_kbps: s.audio_kbps, max_edge: s.video_edge, max_fps: command::slower(s.fps, v.fps),
        };
        let Some(plan) = target::plan(limit, &source) else {
            return Err(Error::LimitTooSmall { least: target::minimum(seconds, streams, v.fps, s.audio_kbps) });
        };
        let r = &mut t.recipe;
        r.picture = Picture::plan(v, r.encoder, plan.max_edge, plan.fps, r.picture.tone_map.is_some());
        r.decode = command::decoding(r.family, v, &r.picture, r.decode != Decode::Processor);
        r.sound = command::sounds(i, &mc_core::kinds::ext(part), plan.audio_kbps, s.remove_audio, self.trim.is_some());
        let mut kbps = plan.video_kbps.min(s.bitrate_kbps.unwrap_or(u32::MAX));
        // only libx264's first pass is much quicker than the encoding itself; the others hit the rate in one
        let two = r.encoder == "libx264";
        if !two {
            let k = match r.encoder {
                "libx265" => 0.97,
                "libsvtav1" => 1.0,
                "libaom-av1" => 0.95,
                // graphics cards write 5 to 8 percent more than asked in short videos
                _ => 0.93,
            };
            kbps = ((kbps as f64 * k) as u32).max(64);
        }
        let notes = PassNotes(self.temp.join(format!("mc-pass-{}-{:x}", std::process::id(), part.as_os_str().len() ^ seconds.to_bits() as usize)));
        if two {
            let _ = std::fs::create_dir_all(&notes.0);
        }
        let log = notes.0.join("pass");
        let mut size = 0;
        for n in 0..target::MAX_ATTEMPTS {
            r.rate = Rate::Kbps(kbps);
            let phase = if n == 0 { Phase::Encode } else { Phase::Again };
            if two && n == 0 {
                self.encode(r, src, i, part, Some((1, &log)), None, (0.0, FIRST_PASS), phase, tell)?;
            }
            let (pass, from) = if two { (Some((2, log.as_path())), if n == 0 { FIRST_PASS } else { 0.0 }) } else { (None, 0.0) };
            self.encode(r, src, i, part, pass, None, (from, 1.0), phase, tell)?;
            size = size_of(part);
            if size <= limit {
                return Ok(());
            }
            let next = target::next_kbps(kbps, size, limit);
            log::info!("{size} bytes instead of {limit}: {kbps} -> {next} kbit/s");
            if next < 64 {
                break;
            }
            kbps = next;
        }
        let _ = std::fs::remove_file(part);
        Err(Error::LimitMissed { bytes: size })
    }
}

struct PassNotes(PathBuf);

impl Drop for PassNotes {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn size_of(p: &Path) -> u64 {
    p.metadata().map_or(0, |m| m.len())
}
