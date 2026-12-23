//! How far the job is and how long it still takes: by the amount of WORK, not by the number of files (four photos and
//! an 8 GB film are not "80 % done" after the photos), each kind with its own measured speed.
use std::collections::HashMap;

use crate::kinds::Kind;

/// Nothing is said before 1 % is done …
const MIN_FRACTION: f64 = 0.01;
/// … and before two seconds were measured.
const MIN_SECONDS: f64 = 2.0;

const KINDS: usize = 3;
/// How many bytes of a kind go by in the time of one byte of a photo, roughly: a film's bytes are read by the graphics
/// card, a photo is encoded several times until it looks right. Only until a kind was measured itself.
const TYPICAL: [f64; KINDS] = {
    let mut t = [1.0; KINDS];
    t[Kind::Video as usize] = 6.0;
    t[Kind::Audio as usize] = 4.0;
    t
};
fn slot(k: Kind) -> usize {
    k as usize
}

/// Time left of one file from its own progress.
pub fn file_eta(elapsed: f64, ratio: f64) -> Option<f64> {
    (ratio >= MIN_FRACTION && elapsed >= MIN_SECONDS).then(|| (elapsed / ratio - elapsed).max(0.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,
    /// Skipped or cancelled: no work was done, so it says nothing about the speed.
    Skipped,
}

/// Works on file numbers (the queue's order); times are seconds of any clock.
pub struct JobEta {
    files: Vec<(Kind, f64)>,
    total: [f64; KINDS],
    finished: [f64; KINDS],
    processed: [f64; KINDS],
    busy: [f64; KINDS],
    active: HashMap<usize, f64>,
    last: f64,
    /// Kinds that run at the same time (photos on the processor beside videos on the graphics card).
    pub parallel: bool,
}

impl JobEta {
    pub fn new(files: impl IntoIterator<Item = (Kind, u64)>, now: f64) -> Self {
        let files: Vec<(Kind, f64)> = files.into_iter().map(|(k, w)| (k, w.max(1) as f64)).collect();
        let mut total = [0.0; KINDS];
        for (k, w) in &files {
            total[slot(*k)] += w;
        }
        Self { files, total, finished: [0.0; KINDS], processed: [0.0; KINDS], busy: [0.0; KINDS], active: HashMap::new(), last: now, parallel: false }
    }

    /// A file that joined while the job runs; its number.
    pub fn add(&mut self, kind: Kind, work: u64) -> usize {
        let w = work.max(1) as f64;
        self.total[slot(kind)] += w;
        self.files.push((kind, w));
        self.files.len() - 1
    }

    fn tick(&mut self, now: f64) {
        let dt = (now - self.last).max(0.0);
        for k in 0..KINDS {
            if self.active.keys().any(|i| slot(self.files[*i].0) == k) {
                self.busy[k] += dt;
            }
        }
        self.last = self.last.max(now);
    }

    pub fn started(&mut self, file: usize, now: f64) {
        self.tick(now);
        if file < self.files.len() {
            self.active.insert(file, 0.0);
        }
    }

    pub fn progress(&mut self, file: usize, ratio: f64, now: f64) {
        self.tick(now);
        if let Some(r) = self.active.get_mut(&file) {
            *r = ratio.clamp(0.0, 1.0);
        }
    }

    pub fn finished(&mut self, file: usize, outcome: Outcome, now: f64) {
        self.tick(now);
        self.active.remove(&file);
        let Some((k, w)) = self.files.get(file).copied() else { return };
        self.finished[slot(k)] += w;
        if outcome != Outcome::Skipped {
            self.processed[slot(k)] += w;
        }
    }

    /// The job stood still (paused): that time says nothing about the speed.
    pub fn paused_until(&mut self, now: f64) {
        self.last = self.last.max(now);
    }

    fn moving(&self, k: usize) -> f64 {
        self.active.iter().filter(|(i, _)| slot(self.files[**i].0) == k).map(|(i, r)| self.files[*i].1 * r).sum()
    }

    fn rates(&self) -> [Option<f64>; KINDS] {
        let mut rates = [None; KINDS];
        for (k, rate) in rates.iter_mut().enumerate() {
            let work = self.processed[k] + self.moving(k);
            if self.busy[k] >= MIN_SECONDS && work > 0.0 {
                *rate = Some(work / self.busy[k]);
            }
        }
        // a kind that has not started yet: what is usual beside the one that was measured
        let known = (0..KINDS).find_map(|k| rates[k].map(|r| r / TYPICAL[k]));
        std::array::from_fn(|k| rates[k].or(known.map(|r| r * TYPICAL[k])))
    }

    /// A kind that is being worked on but could not be measured yet: in a moment more is known than could be guessed.
    fn too_early(&self) -> bool {
        (0..KINDS).any(|k| self.active.keys().any(|i| slot(self.files[*i].0) == k) && self.processed[k] + self.moving(k) <= 0.0)
    }

    fn left(&self, k: usize) -> f64 {
        (self.total[k] - self.finished[k] - self.moving(k)).max(0.0)
    }

    /// The part of the work that is done (0..1), weighted with the time each kind takes.
    pub fn fraction(&self) -> f64 {
        let rates = self.rates();
        let (mut done, mut total) = (0.0, 0.0);
        for (k, rate) in rates.iter().enumerate() {
            let weight = rate.map_or(1.0, |r| 1.0 / r);
            done += (self.finished[k] + self.moving(k)) * weight;
            total += self.total[k] * weight;
        }
        if total > 0.0 { (done / total).min(1.0) } else { 0.0 }
    }

    pub fn remaining(&self) -> Option<f64> {
        if self.fraction() < MIN_FRACTION || self.too_early() {
            return None;
        }
        let rates = self.rates();
        let mut seconds: f64 = 0.0;
        for (k, rate) in rates.iter().enumerate() {
            let left = self.left(k);
            if left > 0.0 {
                let s = left / (*rate)?;
                seconds = if self.parallel { seconds.max(s) } else { seconds + s };
            }
        }
        Some(seconds)
    }
}

/// Keeps the shown time from jumping: the estimated END is averaged, so a steady estimate counts down with the clock.
/// Good news (much sooner than was said) is taken over faster than bad news.
#[derive(Debug, Clone, Copy, Default)]
pub struct Smoother {
    end: Option<f64>,
    last: f64,
}

const TAU: f64 = 6.0;
const TAU_SOONER: f64 = 1.5;

impl Smoother {
    pub fn update(&mut self, remaining: Option<f64>, now: f64) -> Option<f64> {
        if let Some(r) = remaining {
            let end = now + r.max(0.0);
            self.end = Some(match self.end {
                None => end,
                Some(e) => {
                    let wrong = ((e - end) / (end - now).max(1.0)).clamp(0.0, 1.0);
                    let tau = TAU + (TAU_SOONER - TAU) * wrong;
                    e + (1.0 - (-(now - self.last).max(0.0) / tau).exp()) * (end - e)
                }
            });
            self.last = now;
        }
        self.end.map(|e| (e - now).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_and_a_film_count_by_work() {
        // 4 photos of 5 MB, then an 8 GB film that is at 33 % after 12 minutes
        let mut files = vec![(Kind::Image, 5_000_000u64); 4];
        files.push((Kind::Video, 8_000_000_000));
        let mut e = JobEta::new(files, 0.0);
        for i in 0..4 {
            e.started(i, i as f64 * 6.0);
            e.finished(i, Outcome::Done, i as f64 * 6.0 + 6.0);
        }
        e.started(4, 24.0);
        e.progress(4, 0.33, 24.0 + 720.0);
        let left = e.remaining().unwrap();
        assert!((1300.0..1600.0).contains(&left), "{left}");
        assert!((0.3..0.4).contains(&e.fraction()), "{}", e.fraction());
    }

    #[test]
    fn nothing_is_said_too_early_and_skips_do_not_count_as_speed() {
        let mut e = JobEta::new([(Kind::Video, 100), (Kind::Video, 100)], 0.0);
        assert_eq!(e.remaining(), None);
        e.started(0, 0.0);
        e.finished(0, Outcome::Skipped, 0.1);
        assert_eq!(e.remaining(), None, "half is over, but nothing was measured");
        e.started(1, 1.0);
        e.progress(1, 0.5, 11.0);
        assert!((e.remaining().unwrap() - 10.0).abs() < 0.2);
    }

    #[test]
    fn a_pause_does_not_slow_the_estimate() {
        let mut e = JobEta::new([(Kind::Video, 100)], 0.0);
        e.started(0, 0.0);
        e.progress(0, 0.5, 10.0);
        e.paused_until(1000.0);
        e.progress(0, 0.5, 1000.0);
        assert!((e.remaining().unwrap() - 10.0).abs() < 0.1);
    }

    #[test]
    fn kinds_side_by_side_take_the_longer_one() {
        let mut e = JobEta::new([(Kind::Image, 100), (Kind::Video, 100)], 0.0);
        e.parallel = true;
        e.started(0, 0.0);
        e.started(1, 0.0);
        e.progress(0, 0.5, 10.0);
        e.progress(1, 0.25, 10.0);
        assert!((e.remaining().unwrap() - 30.0).abs() < 0.5);
    }

    #[test]
    fn photos_do_not_say_how_long_a_film_takes() {
        // 10 MB of photos in 4 s, and 200 MB of film that is still being looked at
        let mut e = JobEta::new([(Kind::Image, 10_000_000), (Kind::Video, 200_000_000)], 0.0);
        e.parallel = true;
        e.started(0, 0.0);
        e.started(1, 0.0);
        e.finished(0, Outcome::Done, 4.0);
        assert_eq!(e.remaining(), None, "the film shows its speed in a moment");
        e.progress(1, 0.25, 8.0);
        assert!((e.remaining().unwrap() - 24.0).abs() < 0.5);
        // a film that waits for its turn is not taken to be as slow as the photos
        let mut e = JobEta::new([(Kind::Image, 10_000_000), (Kind::Video, 200_000_000)], 0.0);
        e.started(0, 0.0);
        e.finished(0, Outcome::Done, 4.0);
        let left = e.remaining().unwrap();
        assert!((10.0..20.0).contains(&left), "{left}");
    }

    #[test]
    fn good_news_is_taken_over_quickly() {
        let mut s = Smoother::default();
        s.update(Some(300.0), 0.0);
        let mut shown = 300.0;
        for i in 1..=12 {
            shown = s.update(Some(20.0 - i as f64 * 0.5), i as f64 * 0.5).unwrap();
        }
        assert!(shown < 30.0, "{shown}");
    }

    #[test]
    fn the_smoother_counts_down() {
        let mut s = Smoother::default();
        assert_eq!(s.update(Some(100.0), 0.0), Some(100.0));
        let a = s.update(Some(99.0), 1.0).unwrap();
        assert!((a - 99.0).abs() < 0.01);
        let b = s.update(Some(200.0), 2.0).unwrap();
        assert!(b < 120.0, "a jump is taken slowly: {b}");
        assert!((s.update(None, 3.0).unwrap() - (b - 1.0)).abs() < 0.01);
    }
}
