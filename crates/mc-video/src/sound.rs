//! Sound files, and the sound of a film ("Yalnızca Sesi Çıkar").
use std::path::Path;

use mc_core::job::{AudioFormat, Metadata, Settings, Trim};
use mc_core::kinds;

use crate::command;
use crate::job::{Error, Phase, Progress};
use crate::probe::{Info, Tools};
use crate::proc::{self, Control};

/// The extension of the result.
pub fn result_ext(src_ext: &str, f: AudioFormat) -> &'static str {
    match f {
        AudioFormat::Aac => "m4a",
        AudioFormat::Mp3 => "mp3",
        AudioFormat::Opus => "opus",
        AudioFormat::Original => match src_ext {
            "mp3" => "mp3",
            "opus" | "ogg" => "opus",
            _ => "m4a",
        },
    }
}

fn codec_of(ext: &str) -> (&'static str, &'static str) {
    match ext {
        "mp3" => ("mp3", "libmp3lame"),
        "opus" => ("opus", "libopus"),
        _ => ("aac", "aac"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Already as small as wished; it stays.
    Keep,
    /// Taken over without a loss (out of a film, or without the notes).
    Copy,
    Encode {
        kbps: u32,
    },
}

pub fn plan(i: &Info, src_ext: &str, dst_ext: &str, s: &Settings, trim: Option<Trim>) -> Result<Plan, Error> {
    let a = i.audio.first().ok_or_else(|| Error::Failed("no sound".into()))?;
    let seconds = trim.map_or(i.seconds, |t| t.length());
    // Opus says with 96 what the others need 128 for
    let wanted = if dst_ext == "opus" { s.audio_kbps * 3 / 4 } else { s.audio_kbps };
    let wanted = if a.channels > 2 && dst_ext != "mp3" { (wanted * a.channels / 2).min(448) } else { wanted };
    // unknown in Opus and Vorbis files: the size of the whole file says it
    let has = a.kbps.or_else(|| (i.video.is_none() && i.seconds > 0.0).then(|| i.bytes as f64 / 125.0 / i.seconds));
    let mut kbps = has.map_or(wanted, |h| wanted.min(h.round() as u32)).max(24);
    let same = a.codec == codec_of(dst_ext).0;
    if let Some(limit) = s.target_bytes {
        if seconds <= 0.0 {
            return Err(Error::NoLength);
        }
        let most = (limit as f64 * 0.97 - 4000.0) / 125.0 / seconds;
        if most < 16.0 {
            return Err(Error::LimitTooSmall { least: (16.0 * 125.0 * seconds / 0.97 + 5000.0) as u64 });
        }
        kbps = kbps.min(most as u32);
    }
    let small = same && has.is_some_and(|h| h <= kbps as f64 * 1.15);
    if small && trim.is_none() {
        return Ok(if src_ext == dst_ext && s.metadata != Metadata::StripAll { Plan::Keep } else { Plan::Copy });
    }
    Ok(Plan::Encode { kbps })
}

pub fn args(i: &Info, p: &Plan, m: Metadata, trim: Option<Trim>, src: &Path, dst: &Path) -> Vec<String> {
    let ext = kinds::ext(dst);
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"].map(String::from).into();
    if let Some(t) = trim {
        a.extend(["-ss".into(), format!("{:.3}", t.start), "-t".into(), format!("{:.3}", t.length())]);
    }
    a.extend(["-i".into(), src.to_string_lossy().into_owned(), "-map".into(), format!("0:{}", i.audio.first().map_or(0, |a| a.index))]);
    // the picture of the album goes with the song, where the container has a place for it
    let cover = i.cover.filter(|_| ext != "opus" && m != Metadata::StripAll);
    if let Some(c) = cover {
        a.extend(["-map".into(), format!("0:{c}"), "-c:v".into(), "copy".into(), "-disposition:v:0".into(), "attached_pic".into()]);
    }
    match p {
        Plan::Encode { kbps } => {
            a.extend(["-c:a".into(), codec_of(&ext).1.into(), "-b:a".into(), format!("{kbps}k")]);
            if ext == "mp3" && i.audio.first().is_some_and(|a| a.channels > 2) {
                a.extend(["-ac".into(), "2".into()]);
            }
        }
        _ => a.extend(["-c:a".into(), "copy".into()]),
    }
    a.extend(command::metadata(m));
    if ext == "m4a" {
        a.extend(["-movflags".into(), "+faststart".into()]);
    }
    a.push(dst.to_string_lossy().into_owned());
    a
}

/// The size of the result.
pub fn estimate(i: &Info, src_ext: &str, s: &Settings, trim: Option<Trim>) -> Result<u64, Error> {
    let seconds = trim.map_or(i.seconds, |t| t.length());
    let kbps = |k: f64| (k * 125.0 * seconds) as u64 + 4000;
    Ok(match plan(i, src_ext, result_ext(src_ext, s.audio_format), s, trim)? {
        Plan::Keep => i.bytes,
        Plan::Copy if i.video.is_none() => i.bytes,
        Plan::Copy => kbps(i.audio[0].kbps.unwrap_or(s.audio_kbps as f64)),
        Plan::Encode { kbps: k } => kbps(k as f64).min(i.bytes),
    })
}

/// Writes `part`; None = the file stays as it is.
#[allow(clippy::too_many_arguments)]
pub fn compress(t: &Tools, control: &Control, i: &Info, s: &Settings, trim: Option<Trim>, src: &Path, part: &Path, tell: &mut dyn FnMut(Progress)) -> Result<Option<u64>, Error> {
    let (from, to) = (kinds::ext(src), kinds::ext(part));
    let p = plan(i, &from, &to, s, trim)?;
    if p == Plan::Keep {
        return Ok(None);
    }
    let seconds = trim.map_or(i.seconds, |t| t.length());
    let mut run = |i: &Info| {
        proc::run(&t.ffmpeg, &args(i, &p, s.metadata, trim, src, part), control, &mut |n| {
            tell(Progress { phase: Phase::Encode, done: if seconds > 0.0 { (n.seconds / seconds).clamp(0.0, 1.0) } else { 0.0 }, speed: n.speed });
            true
        })
    };
    let r = match run(i) {
        // a picture this container does not take must not cost the song
        Err(proc::Fail::Ffmpeg(_)) if i.cover.is_some() => run(&Info { cover: None, ..i.clone() }),
        r => r,
    };
    if let Err(e) = r {
        let _ = std::fs::remove_file(part);
        return Err(e.into());
    }
    let size = part.metadata().map_or(0, |m| m.len());
    if size == 0 {
        return Err(Error::Failed("ffmpeg wrote nothing".into()));
    }
    // the same kind of file and not smaller: the original is better
    if from == to && trim.is_none() && s.metadata != Metadata::StripAll && size >= i.bytes {
        let _ = std::fs::remove_file(part);
        return Ok(None);
    }
    Ok(Some(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Audio;

    fn song(codec: &str, kbps: Option<f64>, bytes: u64) -> Info {
        Info { seconds: 200.0, bytes, video: None, audio: vec![Audio { index: 0, codec: codec.into(), channels: 2, kbps }], subtitles: vec![], cover: Some(1) }
    }

    #[test]
    fn a_small_song_is_left_alone_and_a_big_one_is_not() {
        let s = Settings::default();
        assert_eq!(plan(&song("mp3", Some(128.0), 3_200_000), "mp3", "mp3", &s, None), Ok(Plan::Keep));
        assert_eq!(plan(&song("mp3", Some(320.0), 8_000_000), "mp3", "mp3", &s, None), Ok(Plan::Encode { kbps: 128 }));
        assert_eq!(plan(&song("pcm_s16le", Some(1411.0), 35_000_000), "wav", "m4a", &s, None), Ok(Plan::Encode { kbps: 128 }));
        assert_eq!(plan(&song("opus", None, 1_500_000), "opus", "opus", &s, None), Ok(Plan::Keep), "the rate comes from the size");
        // nothing is blown up
        assert_eq!(plan(&song("mp3", Some(64.0), 1_600_000), "mp3", "m4a", &s, None), Ok(Plan::Encode { kbps: 64 }));
        let clean = Settings { metadata: Metadata::StripAll, ..s };
        assert_eq!(plan(&song("mp3", Some(128.0), 3_200_000), "mp3", "mp3", &clean, None), Ok(Plan::Copy));
    }

    #[test]
    fn the_limit_holds_for_sound_too() {
        let s = Settings { target_bytes: Some(1_000_000), ..Settings::default() };
        let Ok(Plan::Encode { kbps }) = plan(&song("mp3", Some(320.0), 8_000_000), "mp3", "mp3", &s, None) else { panic!() };
        assert!((30..40).contains(&kbps), "{kbps}");
        let s = Settings { target_bytes: Some(100_000), ..s };
        assert!(matches!(plan(&song("mp3", Some(320.0), 8_000_000), "mp3", "mp3", &s, None), Err(Error::LimitTooSmall { .. })));
    }

    #[test]
    fn the_cover_goes_along_where_it_can() {
        let i = song("mp3", Some(320.0), 8_000_000);
        let has = |d: &str| args(&i, &Plan::Encode { kbps: 96 }, Metadata::Keep, None, Path::new("a.mp3"), Path::new(d)).contains(&"attached_pic".to_string());
        assert_eq!([has("b.mp3"), has("b.m4a"), has("b.opus")], [true, true, false]);
    }
}
