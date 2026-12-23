//! What ffmpeg is told: one `Recipe` per encoding, turned into arguments.
use std::path::Path;

use mc_core::job::{Metadata, Preset, Trim};

use crate::encoders::{self, Family};
use crate::probe::{Hdr, Info, Video};

/// How the frames get to the encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decode {
    Processor,
    /// Decoded, resized and encoded on the card; they never come to the main memory.
    Card,
    /// Decoded on the card, the rest on the processor (turned phone videos, HDR).
    CardCopy,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rate {
    /// The encoder's own number.
    Quality(f64),
    /// The same with a look ahead, for HEVC on NVIDIA cards: measured (December 2026, SSIMULACRA2, three films) a third
    /// smaller at the same look. H.264 and AV1 are better off without. Its numbers are not those of the table, so only
    /// the search uses it.
    Ahead(f64),
    Kbps(u32),
}

impl Rate {
    pub fn with(self, number: f64) -> Rate {
        if let Rate::Ahead(_) = self { Rate::Ahead(number) } else { Rate::Quality(number) }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    None,
    /// Taken over as it is.
    Copy,
    Aac {
        kbps: u32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub encoder: &'static str,
    pub family: Family,
    pub decode: Decode,
    pub rate: Rate,
    pub preset: Preset,
    /// AMD H.264 with B frames.
    pub amf_b: bool,
    pub picture: Picture,
    /// One entry per sound stream of the source.
    pub sound: Vec<Sound>,
    pub metadata: Metadata,
    pub trim: Option<Trim>,
}

/// What happens to the frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The new size as it is shown; None = as it is.
    pub size: Option<(u32, u32)>,
    /// The source has an odd edge: one line is cut, because 4:2:0 needs even ones.
    pub crop: bool,
    pub fps: Option<f64>,
    pub deinterlace: bool,
    /// Transparent parts (GIF) lie on white.
    pub flatten: bool,
    /// HDR becomes SDR.
    pub tone_map: Option<Hdr>,
    /// The pixel format the encoder needs, when the source's will not do.
    pub format: Option<&'static str>,
}

fn even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

/// The size a video gets when its longest edge may be `edge`: never bigger, always even.
pub fn fitted(v: &Video, edge: Option<u32>) -> Option<(u32, u32)> {
    let (w, h) = v.shown();
    let e = edge.filter(|e| w.max(h) > *e)?;
    let k = e as f64 / w.max(h) as f64;
    Some((even(w as f64 * k), even(h as f64 * k)))
}

/// Lower only: asking 60 of a video with 30 changes nothing.
pub fn slower(wanted: Option<f64>, source: Option<f64>) -> Option<f64> {
    wanted.filter(|w| source.is_none_or(|s| *w < s - 0.05))
}

const SOFTWARE: [&str; 4] = ["libx264", "libx265", "libsvtav1", "libaom-av1"];

/// H.264 is always written with 8 bits, 4:2:0: with more many devices show nothing. HEVC and AV1 keep 10 bits.
fn pixel_format(encoder: &str, v: &Video, tone_mapped: bool) -> Option<&'static str> {
    let hardware = !SOFTWARE.contains(&encoder);
    let eight = if hardware { "nv12" } else { "yuv420p" };
    if tone_mapped {
        return Some(eight);
    }
    if encoder.contains("264") {
        return (v.depth != 8 || !v.is_420).then_some(eight);
    }
    if v.is_420 && v.depth <= 10 {
        return None;
    }
    Some(if v.depth <= 8 { eight } else if hardware { "p010le" } else { "yuv420p10le" })
}

impl Picture {
    pub fn plan(v: &Video, encoder: &str, edge: Option<u32>, fps: Option<f64>, can_tone_map: bool) -> Picture {
        // only H.264 has no place for HDR here
        let tone_map = v.hdr.filter(|_| encoder.contains("264") && can_tone_map);
        let size = fitted(v, edge);
        Picture {
            size,
            crop: size.is_none() && (v.w % 2 == 1 || v.h % 2 == 1),
            fps: slower(fps, v.fps),
            deinterlace: v.interlaced,
            flatten: v.transparent,
            tone_map,
            format: pixel_format(encoder, v, tone_map.is_some()),
        }
    }

    /// The filters for frames in the main memory.
    pub fn filters(&self) -> Vec<String> {
        let mut f = vec![];
        if self.deinterlace {
            f.push("bwdif=mode=send_frame".into());
        }
        // before the size: frames that are dropped need not be resized
        if let Some(r) = self.fps {
            f.push(format!("fps={r}"));
        }
        if self.flatten {
            f.push("format=rgba,split[under][over];[under]drawbox=c=white:t=fill:replace=1[white];[white][over]overlay=format=auto".into());
        }
        if self.crop {
            f.push("crop=trunc(iw/2)*2:trunc(ih/2)*2".into());
        }
        if let Some((w, h)) = self.size {
            f.push(format!("scale={w}:{h}:flags=lanczos"));
        }
        if self.tone_map.is_some() {
            // to light, the colours of an ordinary screen, the bright parts rolled off, and back
            f.push("zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=limited".into());
        }
        if let Some(p) = self.format {
            f.push(format!("format={p}"));
        }
        f
    }

    /// The same on the card.
    fn card_filters(&self) -> Vec<String> {
        let mut f = vec![];
        if self.deinterlace {
            f.push("bwdif_cuda=mode=send_frame".into());
        }
        if let Some(r) = self.fps {
            f.push(format!("fps={r}"));
        }
        let mut o = vec![];
        if let Some((w, h)) = self.size {
            // Lanczos: the default loses a visible part of the detail (VMAF 96.4 -> 90.8)
            o.push(format!("w={w}:h={h}:interp_algo=lanczos"));
        }
        if let Some(p) = self.format {
            o.push(format!("format={p}"));
        }
        if !o.is_empty() {
            f.push(format!("scale_cuda={}", o.join(":")));
        }
        f
    }

    /// Whether the card can do all of it.
    fn card_can(&self, v: &Video) -> bool {
        !self.crop && !self.flatten && self.tone_map.is_none() && v.rotation == 0 && v.is_420
    }
}

/// What the video decoder of NVIDIA cards surely reads: codec and the most bits per colour.
fn card_decodes(v: &Video) -> bool {
    let most = match v.codec.as_str() {
        "h264" | "mpeg2video" => 8,
        "hevc" | "av1" | "vp9" => 10,
        _ => return false,
    };
    v.is_420 && v.depth <= most
}

pub fn decoding(f: Family, v: &Video, p: &Picture, cuda: bool) -> Decode {
    if f != Family::Nvenc || !cuda || !card_decodes(v) {
        Decode::Processor
    } else if p.card_can(v) {
        Decode::Card
    } else {
        Decode::CardCopy
    }
}

/// Sounds that MP4 players know; anything else is made AAC.
fn fits_container(codec: &str, ext: &str) -> bool {
    match ext {
        "mkv" => true,
        "mov" | "mp4" | "m4v" => matches!(codec, "aac" | "mp3" | "ac3" | "eac3" | "alac"),
        _ => false,
    }
}

/// A sound that is already as small as wished is not made worse by encoding it again.
pub fn sounds(i: &Info, ext: &str, kbps: u32, remove: bool, trimmed: bool) -> Vec<Sound> {
    if remove {
        return vec![];
    }
    i.audio
        .iter()
        .map(|a| {
            // six speakers need more than two
            let wanted = if a.channels > 2 { (kbps * a.channels / 2).min(448) } else { kbps };
            let small = a.kbps.is_some_and(|k| k <= wanted as f64 * 1.15);
            if small && !trimmed && fits_container(&a.codec, ext) && !a.codec.starts_with("pcm") { Sound::Copy } else { Sound::Aac { kbps: wanted } }
        })
        .collect()
}

/// Subtitles that are text and that the container takes; pictures of text (DVD, Blu-ray) stop ffmpeg.
fn subtitles<'a>(i: &'a Info, ext: &str) -> (Vec<u32>, Option<&'a str>) {
    let (takes, how): (&[&str], _) = match ext {
        "mp4" | "m4v" | "mov" => (&["subrip", "srt", "ass", "ssa", "webvtt", "mov_text", "text", "microdvd", "subviewer", "sami"], "mov_text"),
        "mkv" => (&["subrip", "ass", "ssa", "webvtt"], "copy"),
        _ => return (vec![], None),
    };
    let v: Vec<u32> = i.subtitles.iter().filter(|(_, c)| takes.contains(&c.as_str())).map(|(n, _)| *n).collect();
    let how = (!v.is_empty()).then_some(how);
    (v, how)
}

/// The keys phones and cameras keep the place in; an empty value takes the key away.
const PLACES: [&str; 7] = [
    "location", "location-eng", "com.apple.quicktime.location.ISO6709", "com.apple.quicktime.location.name", "com.apple.quicktime.location.accuracy.horizontal", "xyz", "gps",
];

pub fn metadata(m: Metadata) -> Vec<String> {
    match m {
        // said, so that the day it was filmed stays: galleries sort by it
        Metadata::Keep => vec!["-map_metadata".into(), "0".into()],
        Metadata::StripGps => ["-map_metadata".to_string(), "0".into()].into_iter().chain(PLACES.iter().flat_map(|k| ["-metadata".into(), format!("{k}=")])).collect(),
        Metadata::StripAll => vec!["-map_metadata".into(), "-1".into(), "-map_chapters".into(), "-1".into()],
    }
}

fn trimmed(t: Option<Trim>) -> Vec<String> {
    // before the input: it jumps there instead of decoding everything, and is still exact when encoding
    t.map_or(vec![], |t| vec!["-ss".into(), format!("{:.3}", t.start), "-t".into(), format!("{:.3}", t.length())])
}

fn hardware_input(d: Decode) -> &'static [&'static str] {
    match d {
        Decode::Processor => &[],
        Decode::Card => &["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"],
        Decode::CardCopy => &["-hwaccel", "cuda"],
    }
}

fn text(v: f64, encoder: &str) -> String {
    if encoders::is_whole(encoder) { (v.round() as i64).to_string() } else { format!("{:.1}", v) }
}

/// The encoder's name, speed and rate.
pub fn encoding(r: &Recipe) -> Vec<String> {
    let mut a: Vec<String> = vec!["-c:v".into(), r.encoder.into()];
    let mut add = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
    match r.family {
        Family::Nvenc => {
            add(&["-preset", "p6"]);
            match r.rate {
                // a constant number beats the card's own adaptive quality (VMAF: 15 to 40 percent smaller)
                Rate::Quality(q) => add(&["-rc", "constqp", "-qp", &text(q, r.encoder), "-b:v", "0"]),
                Rate::Ahead(q) => add(&["-tune", "hq", "-rc", "vbr", "-rc-lookahead", "32", "-cq", &text(q, r.encoder), "-b:v", "0"]),
                Rate::Kbps(k) => add(&["-tune", "hq", "-rc", "vbr", "-multipass", "fullres", "-rc-lookahead", "32", "-b:v", &format!("{k}k"), "-maxrate", &format!("{}k", k + 500), "-bufsize", &format!("{}k", k * 2)]),
            }
        }
        Family::Amf => {
            add(&["-quality", "quality"]);
            match r.rate {
                Rate::Quality(q) | Rate::Ahead(q) => {
                    let n = text(q, r.encoder);
                    add(&["-rc", "cqp", "-qp_i", &n, "-qp_p", &n]);
                    if r.amf_b {
                        add(&["-qp_b", &text((q + 2.0).min(51.0), r.encoder)]);
                    }
                }
                Rate::Kbps(k) => add(&["-rc", "vbr_peak", "-b:v", &format!("{k}k"), "-maxrate", &format!("{}k", k + 500)]),
            }
            if r.amf_b {
                add(&["-bf", "3"]);
            }
        }
        Family::Qsv => {
            add(&["-preset", "slower"]);
            match r.rate {
                Rate::Quality(q) | Rate::Ahead(q) => add(&["-global_quality", &text(q, r.encoder)]),
                Rate::Kbps(k) => add(&["-b:v", &format!("{k}k"), "-maxrate", &format!("{}k", k + 500), "-bufsize", &format!("{}k", k * 2)]),
            }
        }
        Family::Cpu => {
            match r.encoder {
                "libsvtav1" => add(&["-preset", &encoders::svt_preset(r.preset).to_string()]),
                "libaom-av1" => add(&["-cpu-used", &encoders::aom_speed(r.preset).to_string(), "-row-mt", "1"]),
                _ => add(&["-preset", r.preset.word()]),
            }
            match r.rate {
                Rate::Quality(q) | Rate::Ahead(q) => {
                    add(&["-crf", &text(q, r.encoder)]);
                    if r.encoder == "libaom-av1" {
                        add(&["-b:v", "0"]);
                    }
                }
                Rate::Kbps(k) => {
                    add(&["-b:v", &format!("{k}k")]);
                    // SVT-AV1 takes a highest rate only together with a quality
                    if r.encoder != "libsvtav1" {
                        add(&["-maxrate", &format!("{}k", k + 500), "-bufsize", &format!("{}k", k * 2)]);
                    }
                }
            }
            if r.encoder == "libx265" {
                add(&["-x265-params", "log-level=error"]);
            }
        }
    }
    a
}

/// Two passes: the first only looks (`1`), the second writes. The path is the prefix of its notes.
pub type Pass<'a> = Option<(u8, &'a Path)>;

/// The file as it is, only with other notes and without what the user does not want in it: nothing is encoded again.
/// None when the container would have to change.
pub fn repack(i: &Info, m: Metadata, remove_audio: bool, src: &Path, dst: &Path) -> Option<Vec<String>> {
    let (from, ext) = (mc_core::kinds::ext(src), mc_core::kinds::ext(dst));
    if from != ext || ext == "gif" {
        return None;
    }
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats", "-i"].map(String::from).into();
    a.push(src.to_string_lossy().into_owned());
    let streams = i.video.iter().map(|v| v.index).chain(i.cover).chain(i.audio.iter().map(|a| a.index).filter(|_| !remove_audio)).chain(subtitles(i, &ext).0);
    for s in streams {
        a.extend(["-map".into(), format!("0:{s}")]);
    }
    a.extend(["-c".into(), "copy".into()]);
    a.extend(metadata(m));
    if matches!(ext.as_str(), "mp4" | "m4v" | "mov") {
        a.extend(["-movflags".into(), "+faststart+use_metadata_tags".into()]);
    }
    if ext == "m4v" {
        a.extend(["-f".into(), "mp4".into()]);
    }
    a.push(dst.to_string_lossy().into_owned());
    Some(a)
}

/// Everything for one encoding of the whole file.
pub fn encode(r: &Recipe, i: &Info, src: &Path, dst: &Path, pass: Pass) -> Vec<String> {
    let ext = dst.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let first = pass.is_some_and(|p| p.0 == 1);
    let mp4 = matches!(ext.as_str(), "mp4" | "m4v" | "mov");
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"].map(String::from).into();
    let video = i.video.as_ref();
    a.extend(hardware_input(r.decode).iter().map(|s| s.to_string()));
    a.extend(trimmed(r.trim));
    a.extend(["-i".into(), src.to_string_lossy().into_owned(), "-map".into(), format!("0:{}", video.map_or(0, |v| v.index))]);
    if !first {
        for s in &i.audio[..r.sound.len().min(i.audio.len())] {
            a.extend(["-map".into(), format!("0:{}", s.index)]);
        }
    }
    let (subs, sub_codec) = if first { (vec![], None) } else { subtitles(i, &ext) };
    for s in &subs {
        a.extend(["-map".into(), format!("0:{s}")]);
    }
    a.extend(encoding(r));
    if let Some((n, log)) = pass {
        a.extend(["-pass".into(), n.to_string(), "-passlogfile".into(), log.to_string_lossy().into_owned()]);
    }
    if r.encoder.contains("hevc") || r.encoder.contains("265") {
        // Apple's players know HEVC only under this name
        if mp4 && !first {
            a.extend(["-tag:v".into(), "hvc1".into()]);
        }
    }
    let filters = if r.decode == Decode::Card { r.picture.card_filters() } else { r.picture.filters() };
    if !filters.is_empty() {
        a.extend(["-vf".into(), filters.join(",")]);
    }
    if first {
        a.extend(["-an", "-f", "null", "NUL"].map(String::from));
        return a;
    }
    if r.sound.is_empty() {
        a.push("-an".into());
    }
    for (n, s) in r.sound.iter().enumerate() {
        match s {
            Sound::None => {}
            Sound::Copy => a.extend([format!("-c:a:{n}"), "copy".into()]),
            Sound::Aac { kbps } => a.extend([format!("-c:a:{n}"), "aac".into(), format!("-b:a:{n}"), format!("{kbps}k")]),
        }
    }
    if let Some(c) = sub_codec {
        a.extend(["-c:s".into(), c.into()]);
    }
    a.extend(metadata(r.metadata));
    if mp4 {
        // the index in front: it starts playing before it is loaded; and Apple's own keys are kept
        a.extend(["-movflags".into(), "+faststart+use_metadata_tags".into()]);
    }
    if ext == "m4v" {
        // by its name ffmpeg takes a writer that knows H.264 only
        a.extend(["-f".into(), "mp4".into()]);
    }
    // the last seconds of sound without a picture (or the reverse) do not stretch the file
    a.extend(["-max_muxing_queue_size".into(), "4096".into(), dst.to_string_lossy().into_owned()]);
    a
}

/// The extension of the result: the source's, when the container can hold what is written.
pub fn result_ext(ext: &str, codec: mc_core::job::Codec) -> &'static str {
    match ext {
        "mov" if codec != mc_core::job::Codec::Av1 => "mov",
        "mkv" => "mkv",
        "m4v" => "m4v",
        _ => "mp4",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Audio;

    fn video() -> Video {
        Video {
            index: 0, codec: "h264".into(), w: 3840, h: 2160, rotation: 0, fps: Some(59.94), pix_fmt: "yuv420p".into(), depth: 8, is_420: true,
            kbps: Some(50_000.0), hdr: None, interlaced: false, transparent: false,
        }
    }

    fn info(v: Video) -> Info {
        Info { seconds: 10.0, bytes: 60_000_000, video: Some(v), audio: vec![Audio { index: 1, codec: "aac".into(), channels: 2, kbps: Some(96.0) }], subtitles: vec![(2, "subrip".into()), (3, "hdmv_pgs_subtitle".into())], cover: None }
    }

    fn recipe(encoder: &'static str, family: Family, v: &Video, edge: Option<u32>) -> Recipe {
        let picture = Picture::plan(v, encoder, edge, None, true);
        Recipe {
            encoder, family, decode: decoding(family, v, &picture, true), rate: Rate::Quality(26.4), preset: Preset::Slow, amf_b: false, picture,
            sound: vec![Sound::Aac { kbps: 128 }], metadata: Metadata::Keep, trim: None,
        }
    }

    fn has(a: &[String], pair: &[&str]) -> bool {
        a.windows(pair.len()).any(|w| w == pair)
    }

    #[test]
    fn upright_and_wide_videos_get_the_same_treatment() {
        let v = video();
        assert_eq!(fitted(&v, Some(1920)), Some((1920, 1080)));
        let up = Video { rotation: 90, ..v.clone() };
        assert_eq!(fitted(&up, Some(1920)), Some((1080, 1920)));
        assert_eq!(fitted(&v, Some(3840)), None);
        assert_eq!(fitted(&Video { w: 1919, h: 803, ..v }, Some(1000)), Some((1000, 418)));
    }

    #[test]
    fn the_card_does_everything_when_it_can() {
        let v = video();
        let r = recipe("h264_nvenc", Family::Nvenc, &v, Some(1920));
        assert_eq!(r.decode, Decode::Card);
        let a = encode(&r, &info(v.clone()), Path::new("a.mkv"), Path::new("b.mp4"), None);
        assert!(has(&a, &["-hwaccel_output_format", "cuda"]));
        assert!(has(&a, &["-vf", "scale_cuda=w=1920:h=1080:interp_algo=lanczos"]));
        assert!(has(&a, &["-qp", "26"]));
        for turned in [Video { rotation: 90, ..v.clone() }, Video { hdr: Some(Hdr::Hlg), depth: 10, codec: "hevc".into(), ..v.clone() }] {
            let r = recipe("h264_nvenc", Family::Nvenc, &turned, Some(1920));
            assert_eq!(r.decode, Decode::CardCopy);
            assert!(!encode(&r, &info(turned), Path::new("a"), Path::new("b.mp4"), None).join(" ").contains("scale_cuda"));
        }
        assert_eq!(recipe("h264_nvenc", Family::Nvenc, &Video { codec: "prores".into(), ..v.clone() }, None).decode, Decode::Processor);
        assert_eq!(recipe("libx264", Family::Cpu, &v, None).decode, Decode::Processor);
    }

    #[test]
    fn h264_is_eight_bits_and_hevc_keeps_ten() {
        let v = Video { depth: 10, pix_fmt: "yuv420p10le".into(), codec: "hevc".into(), ..video() };
        assert_eq!(Picture::plan(&v, "libx264", None, None, true).format, Some("yuv420p"));
        assert_eq!(Picture::plan(&v, "h264_nvenc", None, None, true).format, Some("nv12"));
        assert_eq!(Picture::plan(&v, "libx265", None, None, true).format, None);
        let v = Video { is_420: false, ..v };
        assert_eq!(Picture::plan(&v, "hevc_nvenc", None, None, true).format, Some("p010le"));
        let hdr = Video { hdr: Some(Hdr::Pq), ..v };
        let p = Picture::plan(&hdr, "libx264", None, None, true);
        assert!(p.filters().join(",").contains("tonemap"));
        assert_eq!(Picture::plan(&hdr, "libx265", None, None, true).tone_map, None);
        assert_eq!(Picture::plan(&hdr, "libx264", None, None, false).tone_map, None, "this ffmpeg cannot");
    }

    #[test]
    fn sound_is_copied_when_it_is_small() {
        let i = info(video());
        assert_eq!(sounds(&i, "mp4", 128, false, false), [Sound::Copy]);
        assert_eq!(sounds(&i, "mp4", 64, false, false), [Sound::Aac { kbps: 64 }]);
        assert_eq!(sounds(&i, "mp4", 128, false, true), [Sound::Aac { kbps: 128 }]);
        assert_eq!(sounds(&i, "mp4", 128, true, false), []);
        let six = Info { audio: vec![Audio { index: 1, codec: "dts".into(), channels: 6, kbps: Some(1500.0) }], ..i };
        assert_eq!(sounds(&six, "mp4", 128, false, false), [Sound::Aac { kbps: 384 }]);
    }

    #[test]
    fn only_text_subtitles_and_the_right_labels() {
        let v = video();
        let i = info(v.clone());
        let a = encode(&recipe("libx265", Family::Cpu, &v, None), &i, Path::new("a"), Path::new("b.mp4"), None);
        assert!(has(&a, &["-map", "0:2"]) && !has(&a, &["-map", "0:3"]));
        assert!(has(&a, &["-c:s", "mov_text"]) && has(&a, &["-tag:v", "hvc1"]) && has(&a, &["-crf", "26.4"]));
        let a = encode(&recipe("libx265", Family::Cpu, &v, None), &i, Path::new("a"), Path::new("b.mkv"), None);
        assert!(has(&a, &["-c:s", "copy"]) && !a.contains(&"-tag:v".to_string()));
    }

    #[test]
    fn the_first_pass_writes_nothing() {
        let v = video();
        let r = Recipe { rate: Rate::Kbps(900), ..recipe("libx264", Family::Cpu, &v, None) };
        let a = encode(&r, &info(v), Path::new("a"), Path::new("b.mp4"), Some((1, Path::new("log"))));
        assert_eq!(a.last().unwrap(), "NUL");
        assert!(!a.contains(&"0:1".to_string()) && !a.contains(&"0:2".to_string()));
    }

    #[test]
    fn the_place_goes_and_the_date_stays() {
        let a = metadata(Metadata::StripGps);
        assert!(has(&a, &["-map_metadata", "0"]) && has(&a, &["-metadata", "com.apple.quicktime.location.ISO6709="]));
        assert!(has(&metadata(Metadata::StripAll), &["-map_metadata", "-1"]));
    }

    #[test]
    fn containers() {
        use mc_core::job::Codec::*;
        assert_eq!([result_ext("mov", Hevc), result_ext("mov", Av1), result_ext("avi", H264), result_ext("webm", Av1), result_ext("mkv", H264)], ["mov", "mp4", "mp4", "mp4", "mkv"]);
    }
}
