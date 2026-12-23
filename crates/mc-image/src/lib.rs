//! Pictures: opened in every format people have, written as small as they can be without looking worse.
pub mod enc;
pub mod meta;
pub mod picture;
pub mod show;
pub mod smart;

use mc_core::job::{ImageFormat, Level, Metadata};

pub use enc::{Effort, Format, Quality};
pub use picture::{Opened, Picture, dimensions, format_name, open};

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The file is damaged or not a picture.
    Unreadable(String),
    Encoder(String),
    /// Not even a tiny version fits the size limit.
    TargetTooSmall,
    Stopped,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreadable(e) => write!(f, "unreadable: {e}"),
            Error::Encoder(e) => write!(f, "encoder: {e}"),
            Error::TargetTooSmall => write!(f, "target too small"),
            Error::Stopped => write!(f, "stopped"),
        }
    }
}

impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wish {
    /// As small as it can be while it looks this good.
    Look(Level),
    /// The number the user set.
    Number(u8),
}

/// SSIMULACRA2 scores of the three levels.
pub fn score_of(level: Level) -> f64 {
    match level {
        Level::Small => 62.0,
        Level::Balanced => 75.0,
        Level::Max => 87.0,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub format: ImageFormat,
    /// The longest edge.
    pub edge: Option<u32>,
    pub wish: Wish,
    pub metadata: Metadata,
    pub target: Option<u64>,
    /// What `estimate` found for this file with the same settings: saves the search.
    pub hint: Option<(Format, Quality)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Note {
    /// All EXIF is gone, because the location could not be taken out alone.
    ExifDropped,
    /// It moves; it was left as it is.
    Animated,
    /// It cannot be made smaller; the pixels are the original's.
    Kept,
    /// The original's pixels, packed better: smaller without any loss.
    Lossless,
}

#[derive(Debug, Clone)]
pub struct Done {
    pub bytes: Vec<u8>,
    pub ext: String,
    pub size: (u32, u32),
    pub quality: Option<Quality>,
    /// How close it looks to the original (0-100), when it was measured.
    pub score: Option<f64>,
    pub notes: Vec<Note>,
}

/// What a file will become, without making it.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
    pub bytes: u64,
    pub ext: String,
    pub hint: Option<(Format, Quality)>,
    pub score: Option<f64>,
}

/// The formats a file may get, the most likely first; `ext` is the source's extension. For names, before it is opened.
pub fn possible(ext: &str, choice: ImageFormat) -> Vec<&'static str> {
    match choice {
        ImageFormat::Jpeg => vec!["jpg"],
        ImageFormat::Webp => vec!["webp"],
        ImageFormat::Avif => vec!["avif"],
        ImageFormat::Jxl => vec!["jxl"],
        ImageFormat::Png => vec!["png"],
        ImageFormat::Original => match ext {
            "jpg" => vec!["jpg"],
            "jpeg" => vec!["jpeg"],
            "webp" => vec!["webp"],
            "avif" => vec!["avif"],
            "jxl" => vec!["jxl"],
            "png" => vec!["png", "jpg"],
            _ => vec!["jpg", "png"],
        },
    }
}

fn source_format(f: imagia::Format) -> Option<Format> {
    match f {
        imagia::Format::Jpeg => Some(Format::Jpeg),
        imagia::Format::Png => Some(Format::Png),
        imagia::Format::Webp => Some(Format::Webp),
        imagia::Format::Avif => Some(Format::Avif),
        imagia::Format::Jxl => Some(Format::Jxl),
        _ => None,
    }
}

/// What the picture is written as. Two: both are tried and the smaller one is taken.
fn choose(source: imagia::Format, choice: ImageFormat, p: &Picture) -> Vec<Format> {
    match choice {
        ImageFormat::Jpeg => vec![Format::Jpeg],
        ImageFormat::Webp => vec![Format::Webp],
        ImageFormat::Avif => vec![Format::Avif],
        ImageFormat::Jxl => vec![Format::Jxl],
        ImageFormat::Png => vec![Format::Png],
        ImageFormat::Original => match source_format(source) {
            Some(f) if f != Format::Png => vec![f],
            _ if p.transparent() => vec![Format::Png],
            // letters and lines stay clean in PNG; a photo saved as PNG is many times too big
            _ if p.is_graphic() => vec![Format::Png, Format::Jpeg],
            _ => vec![Format::Jpeg],
        },
    }
}

struct Candidate {
    format: Format,
    quality: Option<Quality>,
    score: Option<f64>,
    /// Ready when making it was the way to know it; otherwise the size per pixel.
    file: Option<Vec<u8>>,
    bytes: f64,
}

/// What 1.x took when the quality was "automatic": big files get a little less.
fn by_size(file: usize) -> u8 {
    match file / 1024 {
        5001.. => 78,
        2001.. => 84,
        1001.. => 88,
        _ => 90,
    }
}

fn candidate(p: &Picture, format: Format, o: &Options, source: usize, search: &smart::Search, stop: &dyn Fn() -> bool) -> Result<Candidate> {
    if format == Format::Png {
        return png(p, o, search);
    }
    if let Some((f, q)) = o.hint
        && f == format
    {
        return Ok(Candidate { format, quality: Some(q), score: None, file: None, bytes: 0.0 });
    }
    let (found, wanted) = match o.wish {
        Wish::Number(n) => {
            let quality = Quality { q: if n == 0 { by_size(source) } else { n }, full_colour: false };
            let (bytes_per_pixel, score) = search.at(format, quality)?;
            (smart::Found { quality, score, bytes_per_pixel }, None)
        }
        Wish::Look(level) => {
            let t = score_of(level);
            let mut found = search.find(format, t, false, stop)?;
            // thin coloured lines need the colour in full; a photo gains nothing from it
            if format == Format::Jpeg && p.channels != 1 && (found.score.is_some_and(|s| s < t) || p.is_graphic()) {
                let full = search.find(format, t, true, stop)?;
                let better = |a: &smart::Found, b: &smart::Found| match (a.score.is_some_and(|s| s >= t), b.score.is_some_and(|s| s >= t)) {
                    (true, false) => true,
                    (false, true) => false,
                    (true, true) => a.bytes_per_pixel < b.bytes_per_pixel,
                    _ => a.score > b.score,
                };
                if better(&full, &found) {
                    found = full;
                }
            }
            (found, Some(t))
        }
    };
    let mut c = Candidate { format, quality: Some(found.quality), score: found.score, file: None, bytes: found.bytes_per_pixel * p.pixels() as f64 };
    if format == Format::Webp && (p.is_graphic() || wanted.is_some_and(|t| found.score.is_some_and(|s| s < t))) {
        let exact = enc::webp_lossless(p)?;
        if (exact.len() as f64) < c.bytes * 1.05 {
            c = Candidate { format, quality: None, score: Some(100.0), bytes: exact.len() as f64, file: Some(exact) };
        }
    }
    Ok(c)
}

/// A PNG with a palette when that looks right, otherwise with every colour.
fn png(p: &Picture, o: &Options, search: &smart::Search) -> Result<Candidate> {
    let exact = |p: &Picture| -> Result<Candidate> {
        let file = enc::png_lossless(p, Effort::Final)?;
        Ok(Candidate { format: Format::Png, quality: None, score: Some(100.0), bytes: file.len() as f64, file: Some(file) })
    };
    let least = match o.wish {
        Wish::Look(Level::Max) => return exact(p),
        Wish::Look(l) => score_of(l),
        Wish::Number(n) if n >= 95 => return exact(p),
        Wish::Number(_) => score_of(Level::Small),
    };
    let file = enc::png_palette(p, Effort::Final)?;
    // the palette was made for the whole picture, so the whole picture is looked at
    let score = match search.judge() {
        Some(_) => smart::Judge::new(p).map(|j| j.score_file(&file)).transpose()?,
        None => None,
    };
    let palette = Candidate { format: Format::Png, quality: None, score, bytes: file.len() as f64, file: Some(file) };
    if score.is_none_or(|s| s >= least) {
        return Ok(palette);
    }
    exact(p)
}

/// The best of the possible formats, for `estimate` and `compress`.
fn best(p: &Picture, source: imagia::Format, len: usize, o: &Options, stop: &dyn Fn() -> bool) -> Result<Candidate> {
    let search = smart::Search::new(p);
    let formats = match o.hint {
        Some((f, _)) => vec![f],
        None => choose(source, o.format, p),
    };
    let mut best: Option<Candidate> = None;
    for f in formats {
        if stop() {
            return Err(Error::Stopped);
        }
        let c = candidate(p, f, o, len, &search, stop)?;
        // JPEG instead of a clean PNG only when it is worth it
        let wins = best.as_ref().is_none_or(|b| c.bytes < b.bytes * if b.format == Format::Png { 0.7 } else { 1.0 });
        if wins {
            best = Some(c);
        }
    }
    best.ok_or_else(|| Error::Encoder("no format".into()))
}

fn moves(file: &[u8], f: imagia::Format) -> bool {
    matches!(f, imagia::Format::Webp | imagia::Format::Png) && imagia::frame_count(file).is_ok_and(|n| n > 1)
}

fn prepared(file: &[u8], o: &Options) -> Result<(Opened, bool)> {
    let mut s = open(file)?;
    // a gray scan is written in gray
    if s.picture.channels == 3 && s.meta.icc.as_deref().is_none_or(|i| meta::icc_fits(i, 3))
        && let Some(g) = s.picture.gray() {
            s.picture = g;
        }
    let before = (s.picture.w, s.picture.h);
    s.picture = s.picture.fit(o.edge)?;
    let resized = before != (s.picture.w, s.picture.h);
    let source = source_format(s.format);
    let to_jpeg = o.format == ImageFormat::Jpeg || (o.format == ImageFormat::Original && source == Some(Format::Jpeg));
    if to_jpeg {
        s.picture = s.picture.flattened();
    }
    // the encoder of JPEG XL writes no profile, and a gray picture cannot carry one made for colours
    let icc = s.meta.icc.take();
    if let Some(icc) = icc {
        let jxl = o.format == ImageFormat::Jxl || (o.format == ImageFormat::Original && source == Some(Format::Jxl));
        if jxl || !meta::icc_fits(&icc, s.picture.channels) {
            let gray_of_srgb = s.picture.channels == 1 && icc.get(16..20) == Some(b"RGB ");
            if !gray_of_srgb
                && icc.get(16..20) != Some(b"CMYK")
                && let Ok(p) = enc::to_imagia(&s.picture).and_then(|i| imagia::to_srgb(&i, &icc).map_err(|e| Error::Encoder(e.to_string()))).and_then(picture::from_imagia)
            {
                s.picture = p;
            }
        } else {
            s.meta.icc = Some(icc);
        }
    }
    Ok((s, resized))
}

pub fn estimate(file: &[u8], o: &Options, stop: &dyn Fn() -> bool) -> Result<Estimate> {
    let format = imagia::Format::detect(file).ok_or(Error::Unreadable("unknown format".into()))?;
    let same = |ext: String| Estimate { bytes: file.len() as u64, ext, hint: None, score: Some(100.0) };
    if moves(file, format) {
        return Ok(same(format_ext(format)));
    }
    let (s, resized) = prepared(file, o)?;
    let c = best(&s.picture, s.format, file.len(), o, stop)?;
    let (m, _) = meta::for_result(&s.meta, o.metadata, o.target.is_some());
    let extra = [&m.exif, &m.icc, &m.xmp, &m.iptc].into_iter().flatten().map(Vec::len).sum::<usize>() as f64;
    let mut bytes = c.bytes + extra;
    if let Some(t) = o.target {
        bytes = bytes.min(t as f64);
    }
    let source = source_format(s.format);
    if o.format == ImageFormat::Original && !resized && bytes >= file.len() as f64 * 0.97 {
        // JPEG gives about 6 percent without loss
        let k = if source == Some(Format::Jpeg) { 0.94 } else { 1.0 };
        return Ok(Estimate { bytes: (file.len() as f64 * k) as u64, ..same(format_ext(s.format)) });
    }
    Ok(Estimate { bytes: bytes as u64, ext: c.format.ext().into(), hint: c.quality.map(|q| (c.format, q)), score: c.score })
}

fn format_ext(f: imagia::Format) -> String {
    match source_format(f) {
        Some(f) => f.ext().into(),
        None if f == imagia::Format::Heif => "heic".into(),
        None if f == imagia::Format::Tiff => "tif".into(),
        None => "bmp".into(),
    }
}

pub fn compress(file: &[u8], o: &Options, stop: &dyn Fn() -> bool) -> Result<Done> {
    let format = imagia::Format::detect(file).ok_or(Error::Unreadable("unknown format".into()))?;
    if moves(file, format) {
        let bytes = meta::clean(file, o.metadata).unwrap_or_else(|| file.to_vec());
        return Ok(Done { bytes, ext: format_ext(format), size: dimensions(file).unwrap_or((0, 0)), quality: None, score: Some(100.0), notes: vec![Note::Animated] });
    }
    let (s, resized) = prepared(file, o)?;
    if stop() {
        return Err(Error::Stopped);
    }
    let p = &s.picture;
    let c = best(p, s.format, file.len(), o, stop)?;
    let (m, lost) = meta::for_result(&s.meta, o.metadata, o.target.is_some());
    let mut notes = vec![];
    if lost {
        notes.push(Note::ExifDropped);
    }
    if stop() {
        return Err(Error::Stopped);
    }
    let pixels = match (c.file, c.quality) {
        (Some(f), _) => f,
        (None, Some(q)) => enc::encode(p, c.format, q, Effort::Final)?,
        _ => return Err(Error::Encoder("no quality".into())),
    };
    let mut d = Done { bytes: meta::write(pixels, &m), ext: c.format.ext().into(), size: (p.w, p.h), quality: c.quality, score: c.score, notes };
    // not worth it: the original's own pixels, packed better when that is possible. They are taken even when they are a
    // little bigger: nothing is lost then.
    let little = file.len() as f64 * if resized { 1.0 } else if s.format == imagia::Format::Jpeg { 0.8 } else { 0.97 };
    if o.format == ImageFormat::Original && (d.bytes.len() as f64) >= little
        && let Some(k) = untouched(file, &s, o)
        && k.bytes.len() as f64 <= d.bytes.len() as f64 * if resized { 1.0 } else { 1.03 }
        && o.target.is_none_or(|t| k.bytes.len() as u64 <= t)
    {
        return Ok(k);
    }
    if let Some(t) = o.target.filter(|t| d.bytes.len() as u64 > *t) {
        let fitted = fit(p, c.format, c.quality, t.saturating_sub((d.bytes.len() as u64).saturating_sub(raw_len(&d, &m))), stop)?;
        d = Done { bytes: meta::write(fitted.0, &m), size: fitted.2, quality: fitted.1, score: None, ..d };
        if d.bytes.len() as u64 > t {
            return Err(Error::TargetTooSmall);
        }
    }
    Ok(d)
}

/// The pixels' share of a finished file.
fn raw_len(d: &Done, m: &imagia::Metadata) -> u64 {
    let extra: usize = [&m.exif, &m.icc, &m.xmp, &m.iptc].into_iter().flatten().map(|v| v.len() + 60).sum();
    (d.bytes.len().saturating_sub(extra)) as u64
}

/// The original without what the user does not want in it; None when that cannot be promised.
fn untouched(file: &[u8], s: &Opened, o: &Options) -> Option<Done> {
    let cleaned = meta::clean(file, o.metadata)?;
    let repacked = match s.format {
        imagia::Format::Jpeg => enc::repack_jpeg(file).ok().map(|f| {
            // written again as it was: with its own orientation and its thumbnail
            let mut own = imagia::metadata(&cleaned).unwrap_or_default();
            own.comments.clear();
            meta::write(f, &own)
        }),
        imagia::Format::Png => enc::repack_png(&cleaned).ok(),
        _ => None,
    };
    let (bytes, note) = match repacked.filter(|r| r.len() < cleaned.len()) {
        Some(r) => (r, Note::Lossless),
        None => (cleaned, Note::Kept),
    };
    Some(Done { bytes, ext: format_ext(s.format), size: dimensions(file)?, quality: None, score: Some(100.0), notes: vec![note] })
}

/// As good as it gets within `target` bytes: first less quality, then a smaller picture.
fn fit(p: &Picture, format: Format, start: Option<Quality>, target: u64, stop: &dyn Fn() -> bool) -> Result<(Vec<u8>, Option<Quality>, (u32, u32))> {
    let start = start.unwrap_or(Quality { q: 80, full_colour: false });
    let mut scale = 1.0;
    let mut work = std::borrow::Cow::Borrowed(p);
    for round in 0..12 {
        // a slightly smaller picture looks better than a very bad big one
        let floor = match (format, round) {
            (Format::Avif, _) => 35,
            (_, 0) => 58,
            _ => 48,
        };
        let smallest = if format == Format::Png {
            enc::png_palette(&work, Effort::Final)?
        } else {
            enc::encode(&work, format, Quality { q: floor, ..start }, Effort::Final)?
        };
        if smallest.len() as u64 <= target {
            if format == Format::Png {
                return Ok((smallest, None, (work.w, work.h)));
            }
            // the sample tells how the size grows with the quality; the whole picture confirms
            let (mut lo, mut hi) = (floor, start.q.max(floor + 1));
            let mut kept = (smallest, floor);
            for _ in 0..7 {
                if stop() {
                    return Err(Error::Stopped);
                }
                if hi <= lo + 1 {
                    break;
                }
                // sizes grow faster than the quality: aim below the middle of what is left by the ratio
                let room = target as f64 / kept.0.len() as f64;
                let guess = lo + ((room.ln() * 28.0).round() as u8).clamp(1, hi - lo - 1);
                let f = enc::encode(&work, format, Quality { q: guess, ..start }, Effort::Final)?;
                if f.len() as u64 <= target {
                    let close = f.len() as f64 > target as f64 * 0.96;
                    (kept, lo) = ((f, guess), guess);
                    if close {
                        break;
                    }
                } else {
                    hi = guess;
                }
            }
            return Ok((kept.0, Some(Quality { q: kept.1, ..start }), (work.w, work.h)));
        }
        if stop() {
            return Err(Error::Stopped);
        }
        scale *= ((target as f64 / smallest.len() as f64).sqrt() * 0.97).min(0.92);
        if (p.w.min(p.h) as f64 * scale) < 32.0 {
            break;
        }
        work = std::borrow::Cow::Owned(p.scaled(scale)?);
    }
    Err(Error::TargetTooSmall)
}

#[cfg(test)]
mod tests;
