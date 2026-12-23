//! With the real ffmpeg (skipped when the computer has none): small films of every awkward kind.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use mc_core::job::{Codec, Level, Make, Metadata, Preset, QualityMode, Settings, Trim};
use mc_video::job::{End, Error, Made, Note, Work};
use mc_video::moving::Wish;
use mc_video::{Control, Encoders, Family, Info, Tools, ffmpeg, moving, preview, probe, proc, sound};

struct Bench {
    dir: PathBuf,
    enc: Encoders,
}

fn bench() -> Option<&'static Bench> {
    static B: OnceLock<Option<Bench>> = OnceLock::new();
    B.get_or_init(|| {
        proc::set_priority(proc::Priority::High);
        let none = Path::new("C:/yok");
        let t = ffmpeg::find(none, none, None)?;
        let dir = std::env::temp_dir().join(format!("mc-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Some(Bench { dir, enc: Encoders::new(t) })
    })
    .as_ref()
}

impl Bench {
    fn tools(&self) -> &Tools {
        self.enc.tools()
    }

    /// A test file, made once.
    fn make(&self, name: &str, args: &str) -> PathBuf {
        static LOCK: Mutex<()> = Mutex::new(());
        let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let out = self.dir.join(name);
        if !out.exists() {
            let a: Vec<String> = "-nostdin -hide_banner -y -loglevel error".split(' ').chain(args.split(' ')).map(String::from).chain([out.to_string_lossy().into_owned()]).collect();
            proc::both(&self.tools().ffmpeg, &a, &Control::new(), std::time::Duration::from_secs(120)).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        out
    }

    fn look(&self, p: &Path) -> Info {
        probe(self.tools(), p, &Control::new()).unwrap()
    }

    fn compress(&self, src: &Path, out: &str, s: &Settings, trim: Option<Trim>) -> (Result<End, Error>, PathBuf) {
        self.with(Family::Cpu, src, out, s, trim)
    }

    fn with(&self, family: Family, src: &Path, out: &str, s: &Settings, trim: Option<Trim>) -> (Result<End, Error>, PathBuf) {
        let part = self.dir.join(out);
        let c = Control::new();
        let w = Work { encoders: &self.enc, family, settings: s, trim, control: &c, temp: &self.dir };
        let mut last = 0.0;
        let r = w.video(src, &self.look(src), &part, None, &mut |p| last = p.done);
        if matches!(&r, Ok(End::Made(m)) if !m.notes.contains(&Note::Repacked)) {
            assert!(last > 0.5, "progress was told: {last}");
        }
        (r, part)
    }
}

fn quick() -> Settings {
    Settings { mode: QualityMode::Manual, crf: 26, preset: Preset::Superfast, video_edge: None, ..Settings::default() }
}

fn made(r: Result<End, Error>) -> Made {
    match r {
        Ok(End::Made(m)) => m,
        r => panic!("{r:?}"),
    }
}

const PHONE: &str = "-f lavfi -i testsrc2=s=640x360:r=30:d=6 -f lavfi -i sine=f=440:d=6 -c:v libx264 -preset ultrafast -qp 8 -c:a aac -b:a 256k -metadata creation_time=2024-05-06T07:08:09Z -metadata location=+37.18+33.21/ -movflags use_metadata_tags";

const HDR: &str = "-f lavfi -i testsrc2=s=640x360:r=25:d=3,format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc -c:v libx265 -x265-params log-level=error:lossless=1";

#[test]
fn measured_quality_makes_it_smaller_and_says_the_size_before() {
    let Some(b) = bench() else { return };
    let src = b.make("phone.mp4", PHONE);
    let s = Settings { mode: QualityMode::Smart, level: Level::Balanced, ..quick() };
    let c = Control::new();
    let i = b.look(&src);
    let w = Work { encoders: &b.enc, family: Family::Cpu, settings: &s, trim: None, control: &c, temp: &b.dir };
    let e = w.estimate(&src, &i).unwrap();
    let h = e.hint.unwrap();
    assert!(h.score > 60.0, "{h:?}");
    let part = b.dir.join("smart.mp4");
    let m = made(w.video(&src, &i, &part, e.hint, &mut |_| ()));
    assert!(m.bytes < i.bytes / 2, "{} of {}", m.bytes, i.bytes);
    let off = (e.bytes as f64 / m.bytes as f64 - 1.0).abs();
    assert!(off < 0.3, "said {} and is {}", e.bytes, m.bytes);
    assert!(!std::fs::read_dir(&b.dir).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("mc-sample") && f.path().read_dir().is_ok_and(|mut d| d.any(|x| x.is_ok_and(|x| x.file_name() == "try.mkv")))), "pieces are removed");
}

#[test]
fn upright_films_get_smaller_the_right_way_round() {
    let Some(b) = bench() else { return };
    let flat = b.make("phone.mp4", PHONE);
    let src = b.make("upright.mp4", &format!("-display_rotation 90 -i {} -c copy", flat.display()));
    assert_eq!(b.look(&src).video.unwrap().shown(), (360, 640));
    let (r, out) = b.compress(&src, "upright-out.mp4", &Settings { video_edge: Some(320), ..quick() }, None);
    assert_eq!(made(r).size, Some((180, 320)));
    let v = b.look(&out).video.unwrap();
    assert_eq!((v.shown(), v.rotation), ((180, 320), 0));
}

#[test]
fn the_place_goes_and_the_day_stays() {
    let Some(b) = bench() else { return };
    let src = b.make("phone.mp4", PHONE);
    let tags = |p: &Path| {
        let a = ["-v", "error", "-show_entries", "format_tags", "-of", "json", &p.to_string_lossy()].map(String::from);
        String::from_utf8(proc::capture(&b.tools().ffprobe, &a, &Control::new(), std::time::Duration::from_secs(60)).unwrap()).unwrap()
    };
    assert!(tags(&src).contains("+37.18"));
    let (r, out) = b.compress(&src, "place.mp4", &Settings { metadata: Metadata::StripGps, ..quick() }, None);
    made(r);
    assert!(!tags(&out).contains("37.18") && tags(&out).contains("2024-05-06"), "{}", tags(&out));
    // already small: only the place leaves, the picture is not touched
    let small = b.make("small.mp4", "-f lavfi -i testsrc2=s=320x180:r=30:d=4 -c:v libx264 -crf 45 -metadata location=+37.18+33.21/ -movflags use_metadata_tags");
    let (r, out) = b.compress(&small, "place2.mp4", &Settings { metadata: Metadata::StripGps, ..quick() }, None);
    assert_eq!(made(r).notes, [Note::Repacked]);
    assert!(!tags(&out).contains("37.18"));
    let (r, out) = b.compress(&small, "place3.mp4", &quick(), None);
    assert_eq!(r, Ok(End::Kept));
    assert!(!out.exists());
}

#[test]
fn the_limit_holds() {
    let Some(b) = bench() else { return };
    let src = b.make("noisy.mp4", "-f lavfi -i testsrc2=s=1280x720:r=60:d=10,noise=alls=20:allf=t -f lavfi -i sine=d=10 -c:v libx264 -preset ultrafast -crf 14 -c:a aac");
    let limit = 1_000_000;
    let (r, out) = b.compress(&src, "limit.mp4", &Settings { target_bytes: Some(limit), ..quick() }, None);
    let m = made(r);
    assert!(m.bytes <= limit && m.bytes > limit * 6 / 10, "{}", m.bytes);
    assert!(m.notes.contains(&Note::Reduced));
    assert_eq!(b.look(&out).audio.len(), 1);
    let (r, _) = b.compress(&src, "limit2.mp4", &Settings { target_bytes: Some(50_000), ..quick() }, None);
    assert!(matches!(r, Err(Error::LimitTooSmall { least }) if least > 50_000), "{r:?}");
}

#[test]
fn awkward_sources() {
    let Some(b) = bench() else { return };
    // odd edges, 4:4:4, ten bits, an old container, HDR, two sounds and subtitles
    let odd = b.make("odd.mkv", "-f lavfi -i testsrc=s=321x181:r=25:d=3 -c:v ffv1");
    let (r, out) = b.compress(&odd, "odd.mp4", &quick(), None);
    made(r);
    let v = b.look(&out).video.unwrap();
    assert_eq!((v.w, v.h, v.pix_fmt.as_str()), (320, 180, "yuv420p"));

    let old = b.make("old.avi", "-f lavfi -i testsrc2=s=352x288:r=25:d=3 -f lavfi -i sine=d=3 -c:v mpeg4 -q:v 2 -c:a pcm_s16le");
    let (r, out) = b.compress(&old, "old.mp4", &quick(), None);
    made(r);
    assert_eq!(b.look(&out).audio[0].codec, "aac");

    std::fs::write(b.dir.join("t.srt"), "1\n00:00:00,500 --> 00:00:02,000\nMerhaba\n").unwrap();
    let two = b.make("two.mkv", &format!("-f lavfi -i testsrc2=s=640x360:r=25:d=3 -f lavfi -i sine=f=300:d=3 -f lavfi -i sine=f=600:d=3 -i {} -map 0 -map 1 -map 2 -map 3 -c:v libx264 -qp 5 -c:a flac -c:s srt", b.dir.join("t.srt").display()));
    let (r, out) = b.compress(&two, "two.mp4", &quick(), None);
    made(r);
    let i = b.look(&out);
    assert_eq!((i.audio.len(), i.subtitles.len()), (2, 1));

    let hdr = b.make("hdr.mkv", HDR);
    assert!(b.look(&hdr).video.unwrap().hdr.is_some());
    let (r, out) = b.compress(&hdr, "hdr.mkv.mp4", &quick(), None);
    assert_eq!(made(r).notes, [Note::ToneMapped]);
    let v = b.look(&out).video.unwrap();
    assert_eq!((v.depth, v.hdr), (8, None));
    let (r, out) = b.compress(&hdr, "hdr-hevc.mp4", &Settings { codec: Codec::Hevc, ..quick() }, None);
    assert_eq!(made(r).notes, []);
    let v = b.look(&out).video.unwrap();
    assert!(v.depth == 10 && v.hdr.is_some(), "HEVC keeps HDR: {v:?}");
}

#[test]
fn a_cut_is_exact_and_damage_is_told() {
    let Some(b) = bench() else { return };
    let src = b.make("phone.mp4", PHONE);
    let (r, out) = b.compress(&src, "cut.mp4", &quick(), Some(Trim { start: 1.5, end: 3.5, total: 6.0 }));
    made(r);
    let i = b.look(&out);
    assert!((i.seconds - 2.0).abs() < 0.12, "{}", i.seconds);
    let bad = b.dir.join("bad.mp4");
    std::fs::write(&bad, vec![7u8; 50_000]).unwrap();
    assert!(probe(b.tools(), &bad, &Control::new()).is_err());
}

#[test]
fn stopping_leaves_nothing() {
    let Some(b) = bench() else { return };
    let src = b.make("long.mp4", "-f lavfi -i testsrc2=s=1280x720:r=30:d=60 -c:v libx264 -preset ultrafast -qp 20");
    let c = Control::new();
    let s = Settings { preset: Preset::Slower, ..quick() };
    let w = Work { encoders: &b.enc, family: Family::Cpu, settings: &s, trim: None, control: &c, temp: &b.dir };
    let part = b.dir.join("stopped.mp4");
    let r = w.video(&src, &b.look(&src), &part, None, &mut |p| {
        if p.done > 0.02 {
            c.stop();
        }
    });
    assert_eq!(r, Err(Error::Stopped));
    assert!(!part.exists());
}

#[test]
fn moving_pictures() {
    let Some(b) = bench() else { return };
    let src = b.make("phone.mp4", PHONE);
    let i = b.look(&src);
    let c = Control::new();
    let s = quick();
    let gif = b.dir.join("m.gif");
    let (n, size) = moving::make(b.tools(), &c, &i, &s, Wish { edge: Some(Some(320)), fps: None }, Make::Gif, None, &src, &gif, &mut |_| ()).unwrap().unwrap();
    assert!(n > 10_000 && size == Some((320, 180)));
    // and back: a GIF as a film and as WebP, both smaller
    let g = b.look(&gif);
    assert!((g.seconds - 6.0).abs() < 0.2, "{g:?}");
    let (r, out) = b.compress(&gif, "gif.mp4", &s, None);
    assert!(made(r).bytes < n);
    assert_eq!(b.look(&out).video.unwrap().pix_fmt, "yuv420p");
    let webp = b.dir.join("m.webp");
    let (w, _) = moving::make(b.tools(), &c, &g, &s, Wish::default(), Make::Webp, None, &gif, &webp, &mut |_| ()).unwrap().unwrap();
    assert!(w < n && std::fs::read(&webp).unwrap().windows(4).any(|x| x == b"ANMF"));
    // a limit makes it smaller until it fits
    let lim = Settings { target_bytes: Some(n / 3), ..s };
    let (n2, size) = moving::make(b.tools(), &c, &i, &lim, Wish { edge: Some(Some(320)), fps: None }, Make::Gif, None, &src, &b.dir.join("l.gif"), &mut |_| ()).unwrap().unwrap();
    assert!(n2 <= n / 3 && size.unwrap().0 < 320);
}

#[test]
fn sounds() {
    let Some(b) = bench() else { return };
    let c = Control::new();
    let s = Settings::default();
    b.make("cover.png", "-f lavfi -i testsrc=s=200x200 -frames:v 1");
    let song = b.make("song.mp3", &format!("-f lavfi -i anoisesrc=d=8:c=pink -i {} -map 0 -map 1 -c:a libmp3lame -b:a 320k -c:v copy -disposition:v attached_pic -metadata title=Şarkı", b.dir.join("cover.png").display()));
    let i = b.look(&song);
    assert!(i.is_sound() && i.cover.is_some());
    for out in ["s.mp3", "s.m4a", "s.opus"] {
        let part = b.dir.join(out);
        let n = sound::compress(b.tools(), &c, &i, &s, None, &song, &part, &mut |_| ()).unwrap().unwrap();
        assert!(n < i.bytes * 6 / 10, "{out}: {n} of {}", i.bytes);
        let o = b.look(&part);
        assert!((o.seconds - 8.0).abs() < 0.2, "{out}: {}", o.seconds);
        assert_eq!(o.cover.is_some(), out != "s.opus", "{out}");
        let e = sound::estimate(&i, "mp3", &Settings { audio_format: match out { "s.mp3" => mc_core::job::AudioFormat::Mp3, "s.m4a" => mc_core::job::AudioFormat::Aac, _ => mc_core::job::AudioFormat::Opus }, ..s.clone() }, None).unwrap();
        assert!((e as f64 / n as f64 - 1.0).abs() < 0.35, "{out}: said {e}, is {n}");
    }
    // the sound of a film: taken over as it is when it is small enough
    let film = b.make("phone.mp4", PHONE);
    let fi = b.look(&film);
    let n = sound::compress(b.tools(), &c, &fi, &Settings { audio_kbps: 320, ..s.clone() }, None, &film, &b.dir.join("film.m4a"), &mut |_| ()).unwrap();
    assert!(n.is_some());
    assert!(b.look(&b.dir.join("film.m4a")).is_sound());
}

#[test]
fn what_the_window_shows() {
    let Some(b) = bench() else { return };
    let src = b.make("phone.mp4", PHONE);
    let c = Control::new();
    let i = b.look(&src);
    let jpg = preview::frame(b.tools(), &c, &src, 2.0, 200).unwrap();
    assert_eq!(&jpg[..2], [0xFF, 0xD8]);
    assert!(!preview::frame(b.tools(), &c, &src, 999.0, 200).unwrap().is_empty(), "behind the end: the first one");
    let s = Settings { video_edge: Some(320), ..quick() };
    let w = Work { encoders: &b.enc, family: Family::Cpu, settings: &s, trim: None, control: &c, temp: &b.dir };
    let p = w.piece(&src, &i, 5.5, 2.0, None, &b.dir.join("piece")).unwrap();
    assert_eq!(p.start, 4.0);
    let (x, y) = (b.look(&p.before), b.look(&p.after));
    assert_eq!(x.video.as_ref().unwrap().shown(), y.video.as_ref().unwrap().shown());
    assert!((x.seconds - y.seconds).abs() < 0.05);
}

/// Only where the card is: `cargo test -- --ignored card`.
#[test]
#[ignore = "needs a graphics card"]
fn every_encoder_of_this_card() {
    let Some(b) = bench() else { return };
    let src = b.make("noisy.mp4", "-f lavfi -i testsrc2=s=1280x720:r=60:d=10,noise=alls=20:allf=t -f lavfi -i sine=d=10 -c:v libx264 -preset ultrafast -crf 14 -c:a aac");
    let hdr = b.make("hdr.mkv", HDR);
    for f in b.enc.families() {
        for codec in [Codec::H264, Codec::Hevc, Codec::Av1] {
            let Some(e) = b.enc.encoder(f, codec) else {
                println!("{} {}: not here", f.word(), codec.word());
                continue;
            };
            for (name, s, edge) in [("manual", quick(), None), ("small", Settings { mode: QualityMode::Smart, level: Level::Small, ..quick() }, Some(854)), ("limit", Settings { target_bytes: Some(2_000_000), ..quick() }, None)] {
                let s = Settings { codec, video_edge: edge, ..s };
                let clock = std::time::Instant::now();
                let (r, _) = b.with(f, &src, &format!("card-{e}-{name}.mp4"), &s, None);
                let m = made(r);
                assert_eq!(m.family, f, "{e} {name}");
                println!("{e} {name}: {} bytes, score {:?}, {:.1} s, {:?}", m.bytes, m.score, clock.elapsed().as_secs_f64(), m.notes);
            }
            let (r, out) = b.with(f, &hdr, &format!("card-{e}-hdr.mp4"), &Settings { codec, ..quick() }, None);
            let v = b.look(&out).video.unwrap();
            println!("{e} hdr: {:?} depth {} hdr {:?}", made(r).notes, v.depth, v.hdr);
            assert_eq!(v.hdr.is_some(), codec != Codec::H264, "{e}");
        }
    }
}
