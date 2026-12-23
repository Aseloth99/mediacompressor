//! What the window shows before anything is written: a file with these or those settings, next to the original.
use std::path::Path;

use mc_core::job::{Settings, Trim};
use mc_core::kinds::Kind;
use mc_video::Control;
use mc_video::preview::Piece;

use crate::item::{HintFor, Item, Trouble};
use crate::work::{End, film_trouble, image_options, io_trouble};
use crate::Engine;

fn reason(e: End) -> Trouble {
    match e {
        End::Failed(t) => t,
        _ => Trouble::new("stopped", ""),
    }
}

fn image_trouble(e: mc_image::Error) -> Trouble {
    match e {
        mc_image::Error::Stopped => Trouble::new("stopped", ""),
        mc_image::Error::TargetTooSmall => Trouble::new("limit_missed", ""),
        mc_image::Error::Unreadable(e) => Trouble::new("damaged", e),
        mc_image::Error::Encoder(e) => Trouble::new("failed", e),
    }
}

impl Engine {
    fn known(&self, id: u64) -> Result<Item, Trouble> {
        self.item(id).ok_or_else(|| Trouble::new("gone", ""))
    }

    /// The hint of the estimate, when these settings are the ones it was made for.
    fn hint(&self, i: &Item, general: &Settings) -> HintFor {
        i.guess_for(general).map_or(HintFor::None, |g| g.hint.clone())
    }

    /// The photo as it would be written, with the settings `general` instead of the list's.
    pub fn try_image(&self, id: u64, general: &Settings, control: &Control) -> Result<mc_image::Done, Trouble> {
        let i = self.known(id)?;
        let file = std::fs::read(&i.path).map_err(|e| io_trouble(&e))?;
        let o = image_options(&general.for_file(&i.overrides), &self.hint(&i, general));
        let mut d = mc_image::compress(&file, &o, &|| control.stopped()).map_err(image_trouble)?;
        // with the estimate's quality nothing is measured again: what was measured then still holds
        d.score = d.score.or_else(|| i.guess_for(general)?.score);
        Ok(d)
    }

    /// Only its size and how good it would look.
    pub fn try_image_size(&self, id: u64, general: &Settings, control: &Control) -> Result<mc_image::Estimate, Trouble> {
        let i = self.known(id)?;
        let file = std::fs::read(&i.path).map_err(|e| io_trouble(&e))?;
        mc_image::estimate(&file, &image_options(&general.for_file(&i.overrides), &HintFor::None), &|| control.stopped()).map_err(image_trouble)
    }

    /// A piece of the film before and after, into `dir`; `at` None = where there is something to see.
    pub fn try_film(&self, id: u64, general: &Settings, at: Option<f64>, seconds: f64, dir: &Path, control: &Control) -> Result<Piece, Trouble> {
        let i = self.known(id)?;
        let enc = self.encoders().ok_or_else(|| Trouble::new("no_ffmpeg", ""))?;
        let info = i.info.as_ref().ok_or_else(|| Trouble::new("not_ready", ""))?;
        let s = general.for_file(&i.overrides);
        let at = at.unwrap_or_else(|| i.overrides.trim.map_or_else(|| mc_video::preview::first_look(info.seconds), |t: Trim| (t.start + t.end - seconds).max(0.0) / 2.0));
        let hint = if let HintFor::Video(h) = self.hint(&i, general) { Some(h) } else { None };
        // the whole film decides about the numbers, not the part that is kept
        self.film(&enc, &s, None, control).piece(&i.path, info, at, seconds, hint, dir).map_err(|e| reason(film_trouble(e)))
    }

    /// One frame of a film as JPEG.
    pub fn frame(&self, id: u64, seconds: f64, edge: u32, control: &Control) -> Result<Vec<u8>, Trouble> {
        let i = self.known(id)?;
        if i.kind != Kind::Video {
            return Err(Trouble::new("damaged", ""));
        }
        let enc = self.encoders().ok_or_else(|| Trouble::new("no_ffmpeg", ""))?;
        let v = mc_video::preview::frame(enc.tools(), control, &i.path, seconds, edge).map_err(|e| crate::work::explain(&e.to_string()))?;
        if v.is_empty() { Err(Trouble::new("damaged", "")) } else { Ok(v) }
    }
}
