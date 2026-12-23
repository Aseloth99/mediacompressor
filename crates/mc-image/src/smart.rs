//! "Akıllı Kalite": the smallest file that still LOOKS the same, found by measuring. SSIMULACRA2 says how different two
//! pictures look to people: 100 the same, 90 no difference even side by side, 70 good, 50 clearly worse.
use fast_ssim2::{PixelFormat, PixelView, Ssimulacra2Reference};

use crate::enc::{self, Effort, Format, Quality};
use crate::picture::{Picture, from_imagia};
use crate::{Error, Result};

/// Pixels that are looked at while searching. More changes the answer by less than one step of quality.
const SAMPLE: usize = 1_000_000;

/// The original, prepared for many comparisons.
pub struct Judge {
    reference: Ssimulacra2Reference,
    w: u32,
    h: u32,
}

/// What is seen of it: transparent parts lie on gray, so that both light and dark fringes count.
fn seen(p: &Picture) -> Vec<u8> {
    if p.channels != 4 {
        return p.to_rgb().into_owned();
    }
    let mix = |v: u8, a: u8| ((v as u32 * a as u32 + 128 * (255 - a as u32) + 127) / 255) as u8;
    p.px.as_chunks::<4>().0.iter().flat_map(|c| [mix(c[0], c[3]), mix(c[1], c[3]), mix(c[2], c[3])]).collect()
}

impl Judge {
    /// None for pictures too small to measure.
    pub fn new(p: &Picture) -> Option<Judge> {
        let px = seen(p);
        let v = PixelView::new(&px, p.w, p.h, p.w as usize * 3, PixelFormat::RGB8_SRGB).ok()?;
        Some(Judge { reference: Ssimulacra2Reference::new(&v).ok()?, w: p.w, h: p.h })
    }

    pub fn score(&self, p: &Picture) -> Option<f64> {
        if (p.w, p.h) != (self.w, self.h) {
            return None;
        }
        let px = seen(p);
        let v = PixelView::new(&px, p.w, p.h, p.w as usize * 3, PixelFormat::RGB8_SRGB).ok()?;
        self.reference.compare(&v).ok().filter(|s| s.is_finite())
    }

    /// The score of a finished file.
    pub fn score_file(&self, file: &[u8]) -> Result<f64> {
        let image = imagia::Decode::new(file).threads(1).run().map_err(|e| Error::Encoder(e.to_string()))?;
        self.score(&from_imagia(image)?).ok_or_else(|| Error::Encoder("score".into()))
    }
}

/// A quality that was found, and what it costs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    pub quality: Quality,
    /// None: the picture is too small to measure.
    pub score: Option<f64>,
    /// Of the sample, without the headers' share of small files.
    pub bytes_per_pixel: f64,
}

/// One picture and one format; remembers what it tried.
pub struct Search<'a> {
    whole: &'a Picture,
    sample: Option<Picture>,
    judge: Option<Judge>,
}

const BEST: u8 = 97;

fn first_guess(format: Format, target: f64) -> u8 {
    // where most photos end up; a good start saves a try
    let (at_75, per_point) = match format {
        Format::Jpeg => (80.0, 0.95),
        Format::Webp => (80.0, 0.95),
        Format::Avif => (66.0, 1.1),
        _ => (80.0, 0.9),
    };
    (at_75 + (target - 75.0) * per_point).clamp(20.0, 95.0) as u8
}

impl<'a> Search<'a> {
    pub fn new(whole: &'a Picture) -> Search<'a> {
        let sample = whole.sample(SAMPLE);
        let judge = Judge::new(sample.as_ref().unwrap_or(whole));
        Search { whole, sample, judge }
    }

    fn looked_at(&self) -> &Picture {
        self.sample.as_ref().unwrap_or(self.whole)
    }

    pub fn judge(&self) -> Option<&Judge> {
        self.judge.as_ref()
    }

    /// Bytes per pixel and score of the sample at one quality.
    pub fn at(&self, format: Format, quality: Quality) -> Result<(f64, Option<f64>)> {
        let p = self.looked_at();
        let file = enc::encode(p, format, quality, Effort::Trial)?;
        let score = match &self.judge {
            Some(j) => Some(j.score_file(&file)?),
            None => None,
        };
        Ok((file.len() as f64 / p.pixels() as f64, score))
    }

    /// The lowest quality that reaches `target`, or the best there is when none does.
    pub fn find(&self, format: Format, target: f64, full_colour: bool, stop: &dyn Fn() -> bool) -> Result<Found> {
        let quality = |q| Quality { q, full_colour };
        if self.judge.is_none() {
            let (bytes_per_pixel, score) = self.at(format, quality(90))?;
            return Ok(Found { quality: quality(90), score, bytes_per_pixel });
        }
        // below[]: too bad; good: the lowest that was good enough
        let (mut below, mut good): (Option<(u8, f64)>, Option<(u8, f64, f64)>) = (None, None);
        let mut q = first_guess(format, target);
        for _ in 0..8 {
            if stop() {
                return Err(Error::Stopped);
            }
            let (bytes, score) = self.at(format, quality(q))?;
            let score = score.unwrap_or(0.0);
            if score >= target {
                good = Some((q, score, bytes));
                if score < target + 0.4 {
                    break;
                }
            } else {
                below = Some((q, score));
                if q == BEST {
                    return Ok(Found { quality: quality(q), score: Some(score), bytes_per_pixel: bytes });
                }
            }
            q = match (below, good) {
                (Some((lo, _)), Some((hi, ..))) if hi <= lo + 1 => break,
                // between the two, where the line through them meets the target
                (Some((lo, s0)), Some((hi, s1, _))) => {
                    let k = ((target - s0) / (s1 - s0).max(0.01)).clamp(0.1, 0.95);
                    (lo + ((hi - lo) as f64 * k).ceil() as u8).clamp(lo + 1, hi - 1)
                }
                (Some((lo, s)), None) => lo.saturating_add(((target - s) * 1.1).ceil().clamp(2.0, 25.0) as u8).min(BEST),
                (None, Some((hi, s, _))) if hi > 8 => hi.saturating_sub(((s - target) * 1.1).ceil().clamp(2.0, 25.0) as u8).max(5),
                _ => break,
            };
        }
        let (q, score, bytes) = match good {
            Some(g) => g,
            None => {
                let (b, s) = self.at(format, quality(BEST))?;
                (BEST, s.unwrap_or(0.0), b)
            }
        };
        Ok(Found { quality: quality(q), score: Some(score), bytes_per_pixel: bytes })
    }
}
