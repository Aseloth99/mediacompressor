//! What is done with one file.
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use mc_core::job::{ImageFormat, Make, OnExists, QualityMode, Settings, Trim};
use mc_core::kinds::{self, Kind};
use mc_core::names::{self, Exts, Where};
use mc_video::job as film;
use mc_video::{Control, Encoders, Info, moving, sound};

use crate::item::{Facts, Guess, HintFor, Item, Look, Outcome, Trouble};
use crate::{Engine, files};

pub(crate) struct Task {
    pub id: u64,
    pub item: Item,
    /// With this file's exceptions.
    pub settings: Settings,
    pub make: Make,
    pub trim: Option<Trim>,
    pub hint: HintFor,
    pub place: Where,
    pub suffix: String,
    pub on_exists: OnExists,
    pub keep_dates: bool,
    /// It was done before in this session, with other settings.
    pub other_wishes: bool,
    pub exts: Exts,
    pub dst: PathBuf,
    pub control: Control,
}

pub(crate) enum End {
    Done(Outcome),
    Kept(Outcome),
    Skipped(PathBuf),
    Failed(Trouble),
    Stopped,
}

/// No photo is bigger; a file like that would only fill the memory.
const MOST: u64 = 2_000_000_000;

/// The extensions the result may get, the likely one first, the source's own at the end (when the original stays).
pub(crate) fn exts(i: &Item, general: &Settings) -> Exts {
    let own = kinds::ext(&i.path);
    let s = general.for_file(&i.overrides);
    let mut v: Exts = match (i.kind, i.make(general)) {
        (Kind::Image, _) => mc_image::possible(&own, s.image_format).into_iter().map(String::from).collect(),
        (_, Make::Audio) => vec![sound::result_ext(&own, s.audio_format).into()],
        (_, Make::Gif) => vec!["gif".into()],
        (_, Make::Webp) => vec!["webp".into()],
        (_, Make::Video) => vec![mc_video::command::result_ext(&own, s.codec).into()],
    };
    // the original can only stand in for something of its own kind: a film is no answer to "only the sound"
    let same_kind = i.kind == Kind::Image || i.make(general) == if i.kind == Kind::Audio { Make::Audio } else { Make::Video };
    if same_kind && !v.contains(&own) {
        v.push(own);
    }
    v
}

pub(crate) fn image_options(s: &Settings, hint: &HintFor) -> mc_image::Options {
    let wish = match s.mode {
        QualityMode::Smart => mc_image::Wish::Look(s.level),
        // "automatic" beside the user's own video numbers
        QualityMode::Manual if s.image_quality == 0 => mc_image::Wish::Look(Default::default()),
        QualityMode::Manual => mc_image::Wish::Number(s.image_quality),
    };
    let hint = if let HintFor::Image(h) = hint { Some(*h) } else { None };
    mc_image::Options { format: s.image_format, edge: s.image_edge, wish, metadata: s.metadata, target: s.target_bytes, hint }
}

/// ffmpeg's and Windows' words -> a word the window has a sentence for.
pub(crate) fn explain(text: &str) -> Trouble {
    let t = text.to_lowercase();
    let any = |w: &[&str]| w.iter().any(|w| t.contains(w));
    let key = if any(&["no space left", "not enough space", "os error 112", "disk full"]) {
        "disk_full"
    } else if any(&["permission denied", "access is denied", "os error 5"]) {
        "no_access"
    } else if any(&["no such file", "os error 2)", "os error 3)", "cannot find"]) {
        "gone"
    } else if any(&["used by another process", "os error 32"]) {
        "in_use"
    } else if any(&["invalid data", "moov atom", "unreadable", "no video or sound", "end of file"]) {
        "damaged"
    } else {
        "failed"
    };
    // the last line says it best; the rest is in the log
    Trouble::new(key, text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect::<String>())
}

pub(crate) fn io_trouble(e: &io::Error) -> Trouble {
    match e.kind() {
        io::ErrorKind::NotFound => Trouble::new("gone", ""),
        io::ErrorKind::PermissionDenied => Trouble::new("no_access", ""),
        io::ErrorKind::StorageFull => Trouble::new("disk_full", ""),
        _ => explain(&e.to_string()),
    }
}

pub(crate) fn film_trouble(e: film::Error) -> End {
    End::Failed(match e {
        film::Error::Stopped => return End::Stopped,
        film::Error::Failed(t) => explain(&t),
        film::Error::LimitTooSmall { least } => Trouble::new("limit_too_small", least.to_string()),
        film::Error::LimitMissed { bytes } => Trouble::new("limit_missed", bytes.to_string()),
        film::Error::NoLength => Trouble::new("no_length", ""),
    })
}

fn film_facts(i: &Info) -> Facts {
    let v = i.video.as_ref();
    let (w, h) = v.map_or((0, 0), |v| v.shown());
    let kbps = (i.seconds > 0.0).then(|| i.bytes as f64 / 125.0 / i.seconds);
    Facts {
        w, h, seconds: i.seconds, codec: v.map(|v| v.codec.clone()).or_else(|| i.audio.first().map(|a| a.codec.clone())).unwrap_or_default(), fps: v.and_then(|v| v.fps), kbps,
        hdr: v.is_some_and(|v| v.hdr.is_some()), sounds: i.audio.len(), offline: false,
    }
}

fn note_word(n: film::Note) -> &'static str {
    match n {
        film::Note::OnProcessor => "onProcessor",
        film::Note::ToneMapped => "toneMapped",
        film::Note::HdrPale => "hdrPale",
        film::Note::Repacked => "repacked",
        film::Note::Reduced => "reduced",
    }
}

fn image_note(n: mc_image::Note) -> Option<&'static str> {
    Some(match n {
        mc_image::Note::ExifDropped => "exifDropped",
        mc_image::Note::Animated => "animated",
        mc_image::Note::Lossless => "lossless",
        mc_image::Note::Kept => return None,
    })
}

impl Engine {
    pub(crate) fn look_into(&self, path: &Path, kind: Kind) -> (Look, Option<Arc<Info>>) {
        if files::is_offline(path) {
            return (Look::Is(Facts { offline: true, ..Facts::default() }), None);
        }
        if kind == Kind::Image {
            let look = || -> io::Result<Option<Facts>> {
                let mut f = std::fs::File::open(path)?;
                let mut head = vec![];
                // the header says it, in nearly every file
                f.by_ref().take(512 * 1024).read_to_end(&mut head)?;
                let mut size = mc_image::dimensions(&head);
                if size.is_none() && f.metadata()?.len() < MOST {
                    f.read_to_end(&mut head)?;
                    size = mc_image::dimensions(&head);
                }
                Ok(size.map(|(w, h)| Facts { w, h, codec: mc_image::format_name(&head).unwrap_or("").into(), ..Facts::default() }))
            };
            return match look() {
                Ok(Some(f)) => (Look::Is(f), None),
                Ok(None) => (Look::Bad(Trouble::new("damaged", "")), None),
                Err(e) => (Look::Bad(io_trouble(&e)), None),
            };
        }
        let Some(e) = self.encoders() else { return (Look::Bad(Trouble::new("no_ffmpeg", "")), None) };
        match mc_video::probe(e.tools(), path, &Control::new()) {
            Ok(i) => (Look::Is(film_facts(&i)), Some(Arc::new(i))),
            Err(e) => (Look::Bad(explain(&e.to_string())), None),
        }
    }

    /// How big the result will be. None when it was interrupted.
    pub(crate) fn guess(&self, i: &Item, general: &Settings, essence: &Settings, control: &Control) -> Option<Guess> {
        let g = |bytes: u64, keep, hint, score| Guess { settings: essence.clone(), overrides: i.overrides.clone(), bytes, keep, hint, score, failed: false };
        let failed = Guess { failed: true, ..g(i.bytes, false, HintFor::None, None) };
        if i.kind == Kind::Image {
            let o = image_options(essence, &HintFor::None);
            let file = std::fs::read(&i.path).ok()?;
            return match mc_image::estimate(&file, &o, &|| control.stopped()) {
                Ok(e) => {
                    let keep = o.format == ImageFormat::Original && e.bytes as f64 > i.bytes as f64 * 0.995;
                    Some(g(e.bytes, keep, e.hint.map_or(HintFor::None, HintFor::Image), e.score))
                }
                Err(mc_image::Error::Stopped) => None,
                Err(e) => {
                    log::debug!("no estimate for {}: {e}", i.path.display());
                    Some(failed)
                }
            };
        }
        let (enc, info) = (self.encoders()?, i.info.as_ref()?);
        let r = match i.make(general) {
            Make::Audio => sound::estimate(info, &kinds::ext(&i.path), essence, i.trim()).map(|b| g(b, b >= i.bytes, HintFor::None, None)),
            // a GIF's size depends on every pixel of it: nothing is said rather than something wrong
            Make::Gif | Make::Webp => return Some(failed),
            Make::Video => self.film(&enc, essence, i.trim(), control).estimate(&i.path, info).map(|e| g(e.bytes, e.keep, e.hint.map_or(HintFor::None, HintFor::Video), e.hint.map(|h| h.score))),
        };
        match r {
            Ok(g) => Some(g),
            Err(film::Error::Stopped) => None,
            Err(e) => {
                log::debug!("no estimate for {}: {e}", i.path.display());
                (!control.stopped()).then_some(failed)
            }
        }
    }

    pub(crate) fn film<'a>(&'a self, enc: &'a Encoders, s: &'a Settings, trim: Option<Trim>, control: &'a Control) -> film::Work<'a> {
        film::Work { encoders: enc, family: self.family(&s.gpu), settings: s, trim, control, temp: &self.temp }
    }

    pub(crate) fn work(&self, t: &Task) -> End {
        let begun = Instant::now();
        let (src, own) = (&t.item.path, kinds::ext(&t.item.path));
        let mut dst = t.dst.clone();
        // the output folder is the source's: the result gets a name of its own
        if t.place != Where::InPlace && names::key(&dst.with_extension(&own)) == names::key(src) {
            let stem = dst.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            dst = dst.with_file_name(format!("{stem}{}.{}", t.suffix, t.exts.first().unwrap_or(&own)));
        }
        if t.place != Where::InPlace && t.on_exists == OnExists::Skip
            && let Some(p) = names::existing(&dst, &t.exts)
            // what was made from it a moment ago with other settings is made again
            && !(t.other_wishes && t.item.made.as_ref().is_some_and(|m| names::key(&m.path) == names::key(&p))) {
                return End::Skipped(p);
            }
        if !src.is_file() {
            return End::Failed(Trouble::new("gone", ""));
        }
        if t.place == Where::InPlace && !files::has_recycle_bin(src) {
            return End::Failed(Trouble::new("no_bin", ""));
        }
        if let Some(Err(e)) = dst.parent().map(std::fs::create_dir_all) {
            return End::Failed(Trouble::new("no_folder", e.to_string()));
        }
        let end = match t.item.kind {
            Kind::Image => self.image(t, src, &dst),
            _ => self.film_or_sound(t, src, &dst),
        };
        match end {
            End::Done(o) => End::Done(Outcome { took: begun.elapsed().as_secs_f64(), ..o }),
            End::Kept(o) => End::Kept(Outcome { took: begun.elapsed().as_secs_f64(), ..o }),
            End::Failed(e) if t.control.stopped() => {
                log::debug!("stopped: {e:?}");
                End::Stopped
            }
            End::Failed(e) => {
                log::warn!("{}: {} {}", src.display(), e.key, e.detail);
                End::Failed(e)
            }
            end => end,
        }
    }

    fn image(&self, t: &Task, src: &Path, dst: &Path) -> End {
        if t.item.bytes > MOST {
            return End::Failed(Trouble::new("too_big", ""));
        }
        let file = match std::fs::read(src) {
            Ok(f) => f,
            Err(e) => return End::Failed(io_trouble(&e)),
        };
        if file.is_empty() {
            return End::Failed(Trouble::new("damaged", "0 B"));
        }
        let o = image_options(&t.settings, &t.hint);
        // while it is paused the question waits, and with it the search
        let d = match mc_image::compress(&file, &o, &|| !t.control.go_on()) {
            Ok(d) => d,
            Err(mc_image::Error::Stopped) => return End::Stopped,
            Err(mc_image::Error::TargetTooSmall) => return End::Failed(Trouble::new("limit_missed", "")),
            Err(mc_image::Error::Unreadable(e)) => return End::Failed(Trouble::new("damaged", e)),
            Err(mc_image::Error::Encoder(e)) => return End::Failed(Trouble::new("failed", e)),
        };
        let same = d.bytes == file;
        // a JPEG called .jpeg or .jfif keeps its name
        let ext = if d.ext == "jpg" && matches!(kinds::ext(src).as_str(), "jpeg" | "jpg" | "jfif") && o.format == ImageFormat::Original { kinds::ext(src) } else { d.ext.clone() };
        let out = |path: PathBuf, bytes| Outcome {
            path, bytes, w: d.size.0, h: d.size.1, score: d.score, how: if same { "copy".into() } else { d.ext.clone() }, notes: d.notes.iter().filter_map(|n| image_note(*n)).collect(), took: 0.0,
        };
        if same {
            return self.keep(t, src, dst, out(src.to_path_buf(), t.item.bytes));
        }
        let to = dst.with_extension(&ext);
        let part = names::part_path(&to);
        if let Err(e) = std::fs::write(&part, &d.bytes) {
            let _ = std::fs::remove_file(&part);
            return End::Failed(io_trouble(&e));
        }
        if t.place == Where::InPlace && mc_image::open(&d.bytes).is_err() {
            let _ = std::fs::remove_file(&part);
            return End::Failed(Trouble::new("failed", "the result could not be opened"));
        }
        self.put(t, src, &part, &to).map_or_else(End::Failed, |p| End::Done(out(p, d.bytes.len() as u64)))
    }

    fn film_or_sound(&self, t: &Task, src: &Path, dst: &Path) -> End {
        let Some(enc) = self.encoders() else { return End::Failed(Trouble::new("no_ffmpeg", "")) };
        let info = match &t.item.info {
            Some(i) => i.clone(),
            None => match mc_video::probe(enc.tools(), src, &t.control) {
                Ok(i) => Arc::new(i),
                Err(mc_video::Fail::Stopped) => return End::Stopped,
                Err(e) => return End::Failed(explain(&e.to_string())),
            },
        };
        // a film without a picture is a sound; and a sound asked to be a film stays one
        let make = if info.video.is_none() { Make::Audio } else { t.make };
        let to = if make == t.make { dst.to_path_buf() } else { dst.with_extension(sound::result_ext(&kinds::ext(src), t.settings.audio_format)) };
        let part = names::part_path(&to);
        let _ = std::fs::remove_file(&part);
        let last = std::cell::Cell::new(Instant::now() - std::time::Duration::from_secs(1));
        let mut tell = |p: film::Progress| {
            if last.get().elapsed().as_millis() >= 200 || p.done == 0.0 {
                last.set(Instant::now());
                self.progress(t.id, p);
            }
        };
        let shown = info.video.as_ref().map_or((0, 0), |v| v.shown());
        let kept = Outcome { path: src.to_path_buf(), bytes: t.item.bytes, w: shown.0, h: shown.1, score: None, how: "copy".into(), notes: vec![], took: 0.0 };
        let (size, how, score, notes) = match make {
            Make::Audio => match sound::compress(enc.tools(), &t.control, &info, &t.settings, t.trim, src, &part, &mut tell) {
                Ok(Some(_)) => ((0, 0), kinds::ext(&to), None, vec![]),
                Ok(None) => return self.keep(t, src, dst, kept),
                Err(e) => return film_trouble(e),
            },
            Make::Gif | Make::Webp => {
                let wish = moving::Wish { edge: t.item.overrides.video_edge, fps: t.item.overrides.fps };
                match moving::make(enc.tools(), &t.control, &info, &t.settings, wish, make, t.trim, src, &part, &mut tell) {
                    Ok(Some((_, s))) => (s.unwrap_or(shown), kinds::ext(&to), None, vec![]),
                    Ok(None) => return self.keep(t, src, dst, kept),
                    Err(e) => return film_trouble(e),
                }
            }
            Make::Video => {
                let hint = if let HintFor::Video(h) = t.hint { Some(h) } else { None };
                match self.film(&enc, &t.settings, t.trim, &t.control).video(src, &info, &part, hint, &mut tell) {
                    Ok(film::End::Made(m)) => {
                        let how = if m.notes.contains(&film::Note::Repacked) { "copy".into() } else { format!("{} {}", m.codec.word(), m.family.word()) };
                        (m.size.unwrap_or(shown), how, m.score, m.notes.into_iter().map(note_word).collect())
                    }
                    Ok(film::End::Kept) => return self.keep(t, src, dst, kept),
                    Err(e) => return film_trouble(e),
                }
            }
        };
        // "repacked" writes the source's own kind of file
        let (part, to) = if notes.contains(&"repacked") { (part.with_extension(kinds::ext(src)), to.with_extension(kinds::ext(src))) } else { (part, to) };
        let bytes = part.metadata().map_or(0, |m| m.len());
        if t.place == Where::InPlace && make != Make::Gif && make != Make::Webp {
            let wanted = t.trim.map_or(info.seconds, |t| t.length());
            let good = mc_video::probe(enc.tools(), &part, &t.control).is_ok_and(|n| (n.seconds - wanted).abs() < (wanted * 0.02).max(1.0) && n.video.is_some() == (make == Make::Video));
            if !good {
                let _ = std::fs::remove_file(&part);
                return End::Failed(Trouble::new("failed", "the result is not as long as the original"));
            }
        }
        self.put(t, src, &part, &to).map_or_else(End::Failed, |path| End::Done(Outcome { path, bytes, w: size.0, h: size.1, score, how, notes, took: 0.0 }))
    }

    /// The finished part file gets its dates and its name.
    fn put(&self, t: &Task, src: &Path, part: &Path, to: &Path) -> Result<PathBuf, Trouble> {
        if t.keep_dates && let Err(e) = files::copy_dates(src, part) {
            log::info!("dates of {}: {e}", to.display());
        }
        let done = if t.place == Where::InPlace {
            files::replace(part, src, &kinds::ext(to))
        } else {
            files::settle(part, to, t.on_exists == OnExists::Rename)
        };
        done.map_err(|e| {
            // (with the original in the bin and no place found for the new file, the new file is all there is)
            if t.place != Where::InPlace || src.exists() {
                let _ = std::fs::remove_file(part);
            }
            if e.kind() == io::ErrorKind::Unsupported { Trouble::new("no_bin", "") } else { io_trouble(&e) }
        })
    }

    /// The original stays; in an output folder a copy of it completes the set.
    fn keep(&self, t: &Task, src: &Path, dst: &Path, o: Outcome) -> End {
        if !matches!(t.place, Where::Folder { .. }) {
            return End::Kept(o);
        }
        let to = dst.with_extension(kinds::ext(src));
        let part = names::part_path(&to);
        if let Err(e) = std::fs::copy(src, &part) {
            let _ = std::fs::remove_file(&part);
            return End::Failed(io_trouble(&e));
        }
        self.put(t, src, &part, &to).map_or_else(End::Failed, |path| End::Kept(Outcome { path, ..o }))
    }
}
