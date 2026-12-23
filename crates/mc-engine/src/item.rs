//! One file of the queue, and what the window sees of it.
use std::path::{Path, PathBuf};
use std::time::Instant;

use mc_core::job::{Make, Overrides, QualityMode, Settings, Trim};
use mc_core::kinds::{self, Kind};
use mc_video::job::{Hint, Phase};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Waiting,
    Working,
    Done,
    /// Any result would be as big: the original stays (a copy of it lies in the output folder).
    Kept,
    /// Its result was already there.
    Skipped,
    Failed,
    Stopped,
}

impl Status {
    pub fn is_over(self) -> bool {
        !matches!(self, Status::Waiting | Status::Working)
    }
}

/// What the file is, once somebody has looked into it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub w: u32,
    pub h: u32,
    pub seconds: f64,
    pub codec: String,
    pub fps: Option<f64>,
    pub kbps: Option<f64>,
    pub hdr: bool,
    pub sounds: usize,
    /// It lies in the cloud: looking into it would download it.
    pub offline: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Look {
    #[default]
    Not,
    Now,
    Is(Facts),
    /// It cannot be read.
    Bad(Trouble),
}

#[derive(Debug, Clone, PartialEq)]
pub enum HintFor {
    None,
    Image((mc_image::Format, mc_image::Quality)),
    Video(Hint),
}

/// What it will become, for these very settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub settings: Settings,
    pub overrides: Overrides,
    pub bytes: u64,
    pub keep: bool,
    pub hint: HintFor,
    pub score: Option<f64>,
    /// It could not be reckoned (and is not tried again with these settings).
    pub failed: bool,
}

/// Why something did not work: a word the window has a sentence for, and what belongs into it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trouble {
    pub key: &'static str,
    pub detail: String,
}

impl Trouble {
    pub fn new(key: &'static str, detail: impl Into<String>) -> Trouble {
        Trouble { key, detail: detail.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub path: PathBuf,
    pub bytes: u64,
    pub w: u32,
    pub h: u32,
    pub score: Option<f64>,
    /// "h264 nvenc", "avif", "copy": what it was written with.
    pub how: String,
    pub notes: Vec<&'static str>,
    pub took: f64,
}

/// The last result of this session and what it was made with.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub path: PathBuf,
    pub settings: Settings,
    pub overrides: Overrides,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub id: u64,
    pub path: PathBuf,
    pub kind: Kind,
    pub bytes: u64,
    pub look: Look,
    /// ffprobe's answer, kept for the encoding.
    pub info: Option<std::sync::Arc<mc_video::Info>>,
    pub overrides: Overrides,
    pub guess: Option<Guess>,
    pub guessing: bool,
    pub status: Status,
    pub phase: Phase,
    pub done: f64,
    pub speed: Option<f64>,
    pub started: Option<Instant>,
    pub paused_for: f64,
    pub outcome: Option<Outcome>,
    pub made: Option<Made>,
    pub trouble: Option<Trouble>,
    /// The engine's clock at its last change.
    pub rev: u64,
}

impl Item {
    pub fn new(id: u64, path: PathBuf, kind: Kind, bytes: u64) -> Item {
        Item {
            id, path, kind, bytes, look: Look::Not, info: None, overrides: Overrides::default(), guess: None, guessing: false, status: Status::Waiting, phase: Phase::Encode,
            done: 0.0, speed: None, started: None, paused_for: 0.0, outcome: None, made: None, trouble: None, rev: 0,
        }
    }

    pub fn is_gif(&self) -> bool {
        kinds::ext(&self.path) == "gif"
    }

    /// What a moving picture becomes.
    pub fn make(&self, s: &Settings) -> Make {
        match self.kind {
            Kind::Audio => Make::Audio,
            Kind::Image => Make::Video,
            Kind::Video => self.overrides.make.unwrap_or(if self.is_gif() { s.gif_make } else { Make::Video }),
        }
    }

    pub fn trim(&self) -> Option<Trim> {
        self.overrides.trim.and_then(Trim::useful)
    }

    /// The settings that decide what this file becomes. Everything that does not is left at its default, so that moving
    /// the output folder does not throw the estimates away.
    pub fn essence(&self, general: &Settings) -> Settings {
        let (mut s, d) = (general.for_file(&self.overrides), Settings::default());
        (s.output, s.on_exists, s.keep_dates, s.parallel_videos) = (d.output, d.on_exists, d.keep_dates, d.parallel_videos);
        let make = self.make(general);
        if self.kind == Kind::Image {
            (s.codec, s.bitrate_kbps, s.preset, s.video_edge, s.fps, s.remove_audio, s.gif_make) = (d.codec, d.bitrate_kbps, d.preset, d.video_edge, d.fps, d.remove_audio, d.gif_make);
            s.gpu = d.gpu.clone();
        } else {
            (s.image_edge, s.image_format, s.image_quality) = (d.image_edge, d.image_format, d.image_quality);
        }
        if self.kind == Kind::Image || (make == Make::Video && !self.info.as_ref().is_some_and(|i| !i.audio.is_empty())) {
            s.audio_kbps = d.audio_kbps;
        }
        if make != Make::Audio {
            s.audio_format = d.audio_format;
        } else {
            (s.codec, s.bitrate_kbps, s.preset, s.video_edge, s.fps, s.mode, s.level) = (d.codec, d.bitrate_kbps, d.preset, d.video_edge, d.fps, d.mode, d.level);
            s.gpu = d.gpu.clone();
        }
        if s.mode == QualityMode::Smart {
            (s.crf, s.image_quality) = (d.crf, d.image_quality);
        } else {
            s.level = d.level;
        }
        s
    }

    /// The estimate, if it is for these settings.
    pub fn guess_for(&self, general: &Settings) -> Option<&Guess> {
        self.guess.as_ref().filter(|g| g.overrides == self.overrides && g.settings == self.essence(general))
    }

    pub fn left(&self) -> Option<f64> {
        let t = self.started?.elapsed().as_secs_f64() - self.paused_for;
        mc_core::eta::file_eta(t, self.done)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuessView {
    pub bytes: u64,
    pub keep: bool,
    pub score: Option<f64>,
}

/// `Item` in src/lib/api.ts.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub ext: String,
    pub kind: Kind,
    pub bytes: u64,
    pub facts: Option<Facts>,
    pub overrides: Option<Overrides>,
    pub make: Make,
    pub guess: Option<GuessView>,
    pub guessing: bool,
    pub status: Status,
    pub phase: Phase,
    pub done: f64,
    pub speed: Option<f64>,
    pub left: Option<f64>,
    pub outcome: Option<Outcome>,
    pub trouble: Option<Trouble>,
}

fn text(p: Option<&std::ffi::OsStr>) -> String {
    p.unwrap_or_default().to_string_lossy().into_owned()
}

pub fn view(i: &Item, general: &Settings) -> View {
    let trouble = i.trouble.clone().or_else(|| match &i.look {
        Look::Bad(e) => Some(e.clone()),
        _ => None,
    });
    View {
        id: i.id,
        name: text(i.path.file_name()),
        folder: i.path.parent().map(Path::display).map(|d| d.to_string()).unwrap_or_default(),
        ext: kinds::ext(&i.path),
        path: i.path.clone(),
        kind: i.kind,
        bytes: i.bytes,
        facts: if let Look::Is(f) = &i.look { Some(f.clone()) } else { None },
        overrides: Some(i.overrides.clone()).filter(|o| !o.is_empty()),
        make: i.make(general),
        guess: i.guess_for(general).filter(|g| !g.failed).map(|g| GuessView { bytes: g.bytes, keep: g.keep, score: g.score }),
        guessing: i.guessing,
        status: i.status,
        phase: i.phase,
        done: i.done,
        speed: i.speed,
        left: if i.status == Status::Working { i.left() } else { None },
        outcome: i.outcome.clone(),
        trouble,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_estimate_lasts_until_something_that_matters_changes() {
        let mut i = Item::new(1, "C:/a/foto.jpg".into(), Kind::Image, 100);
        let s = Settings::default();
        i.guess = Some(Guess { settings: i.essence(&s), overrides: Overrides::default(), bytes: 50, keep: false, hint: HintFor::None, score: None, failed: false });
        assert!(i.guess_for(&s).is_some());
        assert!(i.guess_for(&Settings { crf: 30, audio_kbps: 64, keep_dates: false, parallel_videos: 3, gpu: "cpu".into(), ..s.clone() }).is_some(), "nothing of a photo");
        assert!(i.guess_for(&Settings { image_edge: Some(100), ..s.clone() }).is_none());
        i.overrides.level = Some(mc_core::job::Level::Small);
        assert!(i.guess_for(&s).is_none());
    }

    #[test]
    fn gifs_and_exceptions_decide_what_is_made() {
        let s = Settings { gif_make: Make::Webp, ..Settings::default() };
        let mut i = Item::new(1, "C:/a/x.gif".into(), Kind::Video, 1);
        assert_eq!(i.make(&s), Make::Webp);
        i.overrides.make = Some(Make::Video);
        assert_eq!(i.make(&s), Make::Video);
        assert_eq!(Item::new(2, "C:/a/x.mp4".into(), Kind::Video, 1).make(&s), Make::Video);
        assert_eq!(Item::new(3, "C:/a/x.mp3".into(), Kind::Audio, 1).make(&s), Make::Audio);
    }
}
