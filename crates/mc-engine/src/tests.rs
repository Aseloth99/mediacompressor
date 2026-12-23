use super::*;
use mc_core::job::{ImageFormat, Level, Make, QualityMode};
use mc_image::{Effort, Format, Picture, Quality};
use std::sync::mpsc::{Receiver, channel};

struct Bench {
    dir: PathBuf,
    e: Arc<Engine>,
    ends: Receiver<Summary>,
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.e.shut_down();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bench(name: &str, s: Settings, guess: bool) -> Bench {
    mc_video::proc::set_priority(mc_video::proc::Priority::High);
    let dir = std::env::temp_dir().join(format!("mc-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::create_dir_all(dir.join("temp")).unwrap();
    let (tx, ends) = channel();
    let e = Engine::new(dir.join("temp"), s, guess, Box::new(move |s| {
        let _ = tx.send(s);
    }));
    Bench { dir, e, ends }
}

impl Bench {
    fn photo(&self, name: &str, seed: u32, f: Format) -> PathBuf {
        let (w, h) = (900u32, 600u32);
        let mut px = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let n = (x.wrapping_mul(seed | 1) ^ y.wrapping_mul(7919)).wrapping_mul(2654435761) >> 27;
                let v = ((x as f32 / 37.0 + seed as f32).sin() * 40.0 + (y as f32 / 23.0).cos() * 50.0 + 110.0) as u32 + n;
                px.extend([v as u8, (v * 7 / 8) as u8, (v / 2 + y / 12) as u8]);
            }
        }
        let p = self.dir.join("in").join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, mc_image::enc::encode(&Picture { w, h, channels: 3, px }, f, Quality { q: 97, full_colour: true }, Effort::Trial).unwrap()).unwrap();
        p
    }

    fn plan(&self) -> Plan {
        Plan { place: Where::Folder { dir: self.dir.join("out"), root: Some(self.dir.join("in")) }, suffix: "-küçük".into(), on_exists: OnExists::Skip, keep_dates: true, only: None, settings: None }
    }

    fn add(&self) -> Vec<u64> {
        self.e.add(&[self.dir.join("in")], Filter::All, true, None)
    }

    fn end(&self) -> Summary {
        self.ends.recv_timeout(Duration::from_secs(300)).expect("the run ends")
    }

    fn until(&self, what: &str, f: impl Fn(&Changes) -> bool) -> Changes {
        for _ in 0..3000 {
            let c = self.e.changes(0);
            if f(&c) {
                return c;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("{what}: {:#?}", self.e.changes(0));
    }

    fn tools(&self) -> Option<Tools> {
        let none = Path::new("C:/yok");
        let t = mc_video::ffmpeg::find(none, none, None)?;
        self.e.set_tools(Some(t.clone()));
        Some(t)
    }

    fn film(&self, t: &Tools, name: &str, args: &str) -> PathBuf {
        let out = self.dir.join("in").join(name);
        let a: Vec<String> = "-nostdin -hide_banner -y -loglevel error".split(' ').chain(args.split(' ')).map(String::from).chain([out.to_string_lossy().into_owned()]).collect();
        mc_video::proc::both(&t.ffmpeg, &a, &Control::new(), Duration::from_secs(120)).unwrap();
        out
    }
}

fn quick() -> Settings {
    Settings { mode: QualityMode::Manual, crf: 28, preset: mc_core::job::Preset::Superfast, gpu: "cpu".into(), image_quality: 70, ..Settings::default() }
}

#[test]
fn a_folder_of_photos() {
    let b = bench("photos", quick(), false);
    for n in 0..6 {
        b.photo(&format!("yaz/foto {n}.jpg"), n, Format::Jpeg);
    }
    let old = b.photo("eski.webp", 9, Format::Webp);
    let day = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_400_000_000);
    std::fs::File::options().write(true).open(&old).unwrap().set_times(std::fs::FileTimes::new().set_modified(day)).unwrap();
    std::fs::write(b.dir.join("in/bozuk.jpg"), b"not a photo at all").unwrap();
    assert_eq!(b.add().len(), 8);
    assert!(b.add().is_empty(), "nothing comes twice");
    assert_eq!(b.e.start(b.plan()), 8);
    assert_eq!(b.e.start(b.plan()), 0, "one run at a time");
    let s = b.end();
    assert_eq!((s.files, s.done, s.failed, s.skipped), (8, 7, 1, 0), "{s:?}");
    assert!(s.after < s.before / 2, "{s:?}");
    let out = b.dir.join("out");
    assert!(out.join("yaz/foto 3.jpg").is_file());
    assert_eq!(out.join("eski.webp").metadata().unwrap().modified().unwrap(), day);
    assert!(names::collect(std::slice::from_ref(&out), None, Filter::All, true).len() == 7 && names::sweep_parts(&out) == 0);
    let c = b.e.changes(0);
    let bad = c.items.iter().find(|i| i.name == "bozuk.jpg").unwrap();
    assert_eq!((bad.status, bad.trouble.as_ref().unwrap().key), (Status::Failed, "damaged"));
    assert!(c.run.is_none() && c.last == Some(s));
    // a second run finds what the first one made
    let ids: Vec<u64> = c.items.iter().map(|i| i.id).collect();
    b.e.again(&ids);
    b.e.start(b.plan());
    let s = b.end();
    assert_eq!((s.skipped, s.failed), (7, 1));
    // other settings: made again, in the same place
    b.e.apply(Settings { image_edge: Some(300), ..quick() }, false);
    b.e.again(&ids);
    b.e.start(b.plan());
    let s = b.end();
    assert_eq!((s.done, s.skipped, s.failed), (7, 0, 1), "{s:?}");
    assert_eq!(names::collect(&[out], None, Filter::All, true).len(), 7);
}

#[test]
fn the_window_hears_only_what_is_new() {
    let b = bench("changes", quick(), false);
    b.photo("a.jpg", 1, Format::Jpeg);
    b.photo("b.jpg", 2, Format::Jpeg);
    let ids = b.add();
    let c = b.until("looked into", |c| c.items.iter().all(|i| i.facts.is_some()));
    assert!(c.full && c.items[0].facts.as_ref().unwrap().w == 900);
    let quiet = b.e.changes(c.rev);
    assert!(!quiet.full && quiet.items.is_empty() && quiet.gone.is_empty());
    b.e.set_overrides(&ids[..1], |o| o.level = Some(Level::Small));
    let c2 = b.e.changes(c.rev);
    assert_eq!(c2.items.iter().map(|i| i.id).collect::<Vec<_>>(), [ids[0]]);
    b.e.remove(&ids[1..]);
    let c3 = b.e.changes(c2.rev);
    assert_eq!((c3.gone, c3.totals.files), (vec![ids[1]], 1));
    b.e.clear(false);
    assert_eq!(b.e.changes(0).totals.files, 0);
}

#[test]
fn sizes_are_said_beforehand() {
    let b = bench("guess", Settings { mode: QualityMode::Smart, ..quick() }, true);
    for n in 0..3 {
        b.photo(&format!("{n}.jpg"), n + 3, Format::Jpeg);
    }
    b.add();
    let c = b.until("reckoned", |c| c.items.iter().all(|i| i.guess.is_some()));
    let said = c.totals.guess.unwrap();
    assert!(said < c.totals.bytes);
    // other settings: other sizes
    b.e.apply(Settings { mode: QualityMode::Smart, level: Level::Small, ..quick() }, true);
    let c = b.until("reckoned again", |c| c.items.iter().all(|i| i.guess.is_some()));
    assert!(c.totals.guess.unwrap() < said);
    let said = c.totals.guess.unwrap();
    b.e.start(b.plan());
    let s = b.end();
    let off = (s.after as f64 / said as f64 - 1.0).abs();
    assert!(off < 0.15, "said {said}, is {}", s.after);
}

#[test]
fn next_to_the_original_and_in_the_same_folder() {
    let b = bench("beside", Settings { image_format: ImageFormat::Webp, ..quick() }, false);
    let p = b.photo("a.png", 1, Format::Png);
    b.photo("a.jpg", 2, Format::Jpeg);
    b.add();
    b.e.start(Plan { place: Where::Beside { suffix: "-küçük".into() }, ..b.plan() });
    assert_eq!(b.end().done, 2);
    let mut names: Vec<String> = std::fs::read_dir(b.dir.join("in")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(names.contains(&"a-küçük.webp".to_string()), "{names:?}");
    // the output folder is the source's own: nothing is written over the source
    let before = std::fs::read(&p).unwrap();
    b.e.clear(false);
    b.e.apply(quick(), false);
    b.e.add(std::slice::from_ref(&p), Filter::All, true, None);
    b.e.start(Plan { place: Where::Folder { dir: b.dir.join("in"), root: None }, ..b.plan() });
    b.end();
    assert_eq!(std::fs::read(&p).unwrap(), before);
}

#[test]
fn stopping_and_joining() {
    let b = bench("stop", Settings { image_format: ImageFormat::Avif, mode: QualityMode::Smart, ..quick() }, false);
    for n in 0..60 {
        b.photo(&format!("{n:02}.jpg"), n, Format::Jpeg);
    }
    let ids = b.add();
    b.e.start(b.plan());
    b.e.pause(true);
    b.until("it stands still", |c| c.run.as_ref().is_some_and(|r| r.paused));
    b.photo("later.jpg", 99, Format::Jpeg);
    b.add();
    b.e.stop_item(ids[59]);
    let c = b.e.changes(0);
    assert_eq!(c.run.as_ref().unwrap().so_far.files, 61, "it joined");
    assert_eq!(c.items[59].status, Status::Stopped);
    b.e.pause(false);
    b.until("some are done", |c| c.run.as_ref().is_none_or(|r| r.so_far.done >= 2));
    b.e.stop();
    let s = b.end();
    assert!(s.ended && s.done >= 2, "{s:?}");
    let c = b.e.changes(0);
    assert!(c.run.is_none() && c.items.iter().all(|i| i.status != Status::Working));
    assert_eq!(names::sweep_parts(&b.dir.join("out")), 0, "nothing half is left");
}

#[test]
fn films_sounds_and_pictures_at_once() {
    let b = bench("films", quick(), true);
    let Some(t) = b.tools() else { return };
    b.film(&t, "klip.mov", "-f lavfi -i testsrc2=s=640x360:r=30:d=4 -f lavfi -i sine=d=4 -c:v libx264 -preset ultrafast -qp 6 -c:a aac -b:a 256k");
    b.film(&t, "ses.wav", "-f lavfi -i anoisesrc=d=5:c=pink");
    b.film(&t, "kucuk.mp4", "-f lavfi -i testsrc2=s=320x180:r=30:d=3 -c:v libx264 -crf 48");
    b.photo("foto.jpg", 4, Format::Jpeg);
    let ids = b.add();
    let c = b.until("reckoned", |c| c.items.iter().all(|i| i.guess.is_some()));
    let by = |c: &Changes, n: &str| c.items.iter().find(|i| i.name == n).unwrap().clone();
    assert!(by(&c, "kucuk.mp4").guess.unwrap().keep);
    assert_eq!(by(&c, "klip.mov").facts.unwrap().sounds, 1);
    let film = by(&c, "klip.mov").id;
    b.e.set_overrides(&[film], |o| o.trim = Some(mc_core::job::Trim { start: 1.0, end: 3.0, total: 4.0 }));
    b.e.start(b.plan());
    let s = b.end();
    assert_eq!((s.done, s.kept, s.failed), (3, 1, 0), "{s:?} {:?}", b.e.changes(0));
    let out = b.dir.join("out");
    for f in ["klip.mov", "ses.m4a", "kucuk.mp4", "foto.jpg"] {
        assert!(out.join(f).is_file(), "{f}");
    }
    let i = mc_video::probe(&t, &out.join("klip.mov"), &Control::new()).unwrap();
    assert!((i.seconds - 2.0).abs() < 0.15);
    assert_eq!(b.e.changes(0).items.iter().find(|i| i.id == film).unwrap().outcome.as_ref().unwrap().how, "h264 cpu");
    // only the sound of it
    b.e.set_overrides(&ids, |o| o.make = Some(Make::Audio));
    b.e.start(Plan { only: Some(vec![film]), ..b.plan() });
    assert_eq!(b.end().done, 1);
    assert!(out.join("klip.m4a").is_file());
}

#[test]
fn troubles_have_names() {
    use super::work::explain;
    assert_eq!(explain("av_interleaved_write_frame(): No space left on device\nError writing trailer").key, "disk_full");
    assert_eq!(explain("[mov] moov atom not found\nx.mp4: Invalid data found when processing input").key, "damaged");
    assert_eq!(explain("C:\\x.mp4: Permission denied").key, "no_access");
    assert_eq!(explain("something new").key, "failed");
}
