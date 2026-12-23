//! Which encoders work on this computer, and what quality each one's numbers mean.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use mc_core::job::{Codec, Preset};
use serde::Serialize;

use crate::probe::Tools;
use crate::proc::{self, Control};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Nvenc,
    Amf,
    Qsv,
    Cpu,
}

impl Family {
    pub const GPUS: [Family; 3] = [Family::Nvenc, Family::Amf, Family::Qsv];

    pub fn word(self) -> &'static str {
        match self {
            Family::Nvenc => "nvenc",
            Family::Amf => "amf",
            Family::Qsv => "qsv",
            Family::Cpu => "cpu",
        }
    }

    pub fn parse(s: &str) -> Option<Family> {
        [Family::Nvenc, Family::Amf, Family::Qsv, Family::Cpu].into_iter().find(|f| f.word() == s)
    }

    pub fn maker(self) -> &'static str {
        match self {
            Family::Nvenc => "NVIDIA",
            Family::Amf => "AMD",
            Family::Qsv => "Intel",
            Family::Cpu => "CPU",
        }
    }
}

/// ffmpeg's name of the encoder. For AV1 on the processor see `Encoders::cpu_av1`.
pub fn name(f: Family, c: Codec) -> &'static str {
    match (f, c) {
        (Family::Nvenc, Codec::H264) => "h264_nvenc",
        (Family::Nvenc, Codec::Hevc) => "hevc_nvenc",
        (Family::Nvenc, Codec::Av1) => "av1_nvenc",
        (Family::Amf, Codec::H264) => "h264_amf",
        (Family::Amf, Codec::Hevc) => "hevc_amf",
        (Family::Amf, Codec::Av1) => "av1_amf",
        (Family::Qsv, Codec::H264) => "h264_qsv",
        (Family::Qsv, Codec::Hevc) => "hevc_qsv",
        (Family::Qsv, Codec::Av1) => "av1_qsv",
        (Family::Cpu, Codec::H264) => "libx264",
        (Family::Cpu, Codec::Hevc) => "libx265",
        (Family::Cpu, Codec::Av1) => "libsvtav1",
    }
}

/// The user's number is libx264's CRF. Each row: what the encoder needs for the same look at CRF 18, 20 ... 32, and the
/// end of its scale. Measured (October 2026, a real phone video, VMAF).
const POINTS: [f64; 8] = [18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 30.0, 32.0];

fn table(encoder: &str) -> Option<([f64; 8], f64)> {
    Some(match encoder {
        "h264_nvenc" => ([21.6, 23.4, 25.1, 26.9, 29.0, 31.2, 33.4, 36.3], 51.0),
        "hevc_nvenc" => ([21.8, 24.0, 25.6, 27.4, 30.1, 32.5, 35.0, 38.4], 51.0),
        "av1_nvenc" | "av1_amf" => ([68.0, 79.8, 94.5, 106.3, 122.7, 139.3, 156.8, 173.6], 255.0),
        "h264_amf" => ([22.4, 24.2, 25.8, 27.4, 29.3, 31.2, 33.2, 35.0], 51.0),
        // with B frames, whose QP is 2 higher: about 25 percent smaller at the same look
        "h264_amf+b" => ([20.5, 22.4, 24.1, 25.8, 28.1, 30.2, 32.0, 34.0], 51.0),
        "hevc_amf" => ([23.4, 25.1, 27.0, 27.6, 28.8, 30.4, 32.2, 34.3], 51.0),
        "libx265" => ([21.7, 23.9, 25.9, 27.7, 30.1, 32.0, 34.0, 36.0], 51.0),
        "libsvtav1" => ([27.3, 31.0, 34.8, 39.2, 47.4, 57.4, 63.0, 63.0], 63.0),
        "libaom-av1" => ([23.1, 27.2, 30.3, 33.7, 39.3, 47.1, 54.1, 60.4], 63.0),
        _ => return None,
    })
}

/// CRF on libx264's scale -> this encoder's own number.
pub fn own_number(encoder: &str, crf: f64) -> f64 {
    let Some((v, top)) = table(encoder) else { return crf.clamp(1.0, 51.0) };
    let i = POINTS[..7].iter().rposition(|p| *p <= crf).unwrap_or(0);
    let slope = (v[i + 1] - v[i]) / 2.0;
    (v[i] + (crf - POINTS[i]) * slope).clamp(0.0, top)
}

/// The hardware's names of its numbers are whole; the processor's encoders take halves.
pub fn is_whole(encoder: &str) -> bool {
    !matches!(encoder, "libx264" | "libx265")
}

pub fn svt_preset(p: Preset) -> u32 {
    match p {
        Preset::Superfast => 11,
        Preset::Veryfast => 10,
        Preset::Faster => 9,
        Preset::Fast => 8,
        Preset::Medium => 6,
        Preset::Slow => 5,
        Preset::Slower => 4,
    }
}

/// Below 6 it takes minutes for seconds (measured: 11 s of video, 3 = 552 s, 6 = 112 s, 5 percent smaller).
pub fn aom_speed(p: Preset) -> u32 {
    if p == Preset::Slower { 5 } else { 6 }
}

/// What this ffmpeg on this computer can do; found by trying, remembered while the program runs.
pub struct Encoders {
    tools: Tools,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    lists: HashMap<&'static str, String>,
    works: HashMap<String, bool>,
    failures: HashMap<String, u32>,
}

/// So many files in a row that only the processor could do: the graphics card is not asked again.
const FAILURES: u32 = 2;

fn has_word(list: &str, word: &str) -> bool {
    list.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).any(|w| w == word)
}

impl Encoders {
    pub fn new(tools: Tools) -> Encoders {
        Encoders { tools, known: Mutex::default() }
    }

    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn list(&self, flag: &'static str) -> String {
        if let Some(l) = self.known().lists.get(flag) {
            return l.clone();
        }
        let args = ["-nostdin", "-hide_banner", flag].map(String::from);
        let l = proc::capture(&self.tools.ffmpeg, &args, &Control::new(), Duration::from_secs(60)).unwrap_or_default();
        let l = String::from_utf8_lossy(&l).into_owned();
        if !l.is_empty() {
            self.known().lists.insert(flag, l.clone());
        }
        l
    }

    pub fn listed(&self, encoder: &str) -> bool {
        has_word(&self.list("-encoders"), encoder)
    }

    pub fn has_filter(&self, filter: &str) -> bool {
        has_word(&self.list("-filters"), filter)
    }

    fn remember(&self, key: &str, f: impl FnOnce() -> bool) -> bool {
        if let Some(w) = self.known().works.get(key) {
            return *w;
        }
        let w = f();
        // two that asked at the same time get one answer
        *self.known().works.entry(key.into()).or_insert(w)
    }

    /// A few black frames through the encoder: listed encoders of a card that is not there fail here.
    pub fn works(&self, encoder: &str) -> bool {
        self.listed(encoder)
            && self.remember(encoder, || {
                // NVENC refuses pictures of 128x128
                let args = ["-nostdin", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=black:s=256x256:r=5:d=0.4", "-frames:v", "3", "-c:v", encoder, "-f", "null", "-"]
                    .map(String::from);
                proc::both(&self.tools.ffmpeg, &args, &Control::new(), Duration::from_secs(25)).is_ok()
            })
    }

    /// Whether this AMD card really makes B frames for H.264 (older ones ignore the wish without a word, and then the
    /// numbers of the table are wrong).
    pub fn amf_b_frames(&self) -> bool {
        self.remember("h264_amf+b", || {
            let file = std::env::temp_dir().join(format!("mc-amf-{}.mkv", std::process::id()));
            let f = file.to_string_lossy().into_owned();
            let make = [
                "-nostdin", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=256x256:rate=25:duration=1", "-frames:v", "16", "-c:v", "h264_amf",
                "-quality", "quality", "-rc", "cqp", "-qp_i", "26", "-qp_p", "26", "-qp_b", "28", "-bf", "3", "-y", &f,
            ]
            .map(String::from);
            let look = ["-v", "error", "-show_entries", "frame=pict_type", "-of", "csv=p=0", &f].map(String::from);
            let c = Control::new();
            let t = Duration::from_secs(25);
            let yes = proc::both(&self.tools.ffmpeg, &make, &c, t).is_ok()
                && proc::capture(&self.tools.ffprobe, &look, &c, t).is_ok_and(|o| String::from_utf8_lossy(&o).lines().any(|l| l.starts_with('B')));
            let _ = std::fs::remove_file(&file);
            yes
        })
    }

    pub fn cuda(&self) -> bool {
        has_word(&self.list("-hwaccels"), "cuda") && self.has_filter("scale_cuda")
    }

    /// The best AV1 encoder on the processor in this build.
    pub fn cpu_av1(&self) -> Option<&'static str> {
        ["libsvtav1", "libaom-av1"].into_iter().find(|e| self.listed(e))
    }

    /// The encoder for this codec in this family; None when it does not work here.
    pub fn encoder(&self, f: Family, c: Codec) -> Option<&'static str> {
        if f == Family::Cpu {
            return if c == Codec::Av1 { self.cpu_av1() } else { Some(name(f, c)).filter(|n| self.listed(n)) };
        }
        Some(name(f, c)).filter(|n| self.works(n))
    }

    pub fn families(&self) -> Vec<Family> {
        Family::GPUS.into_iter().filter(|f| self.works(name(*f, Codec::H264))).chain([Family::Cpu]).collect()
    }

    /// A real file told more than the trial: the card failed where the processor did not.
    pub fn report(&self, encoder: &str, failed: bool) {
        let mut k = self.known();
        if !failed {
            k.failures.remove(encoder);
            return;
        }
        let n = k.failures.entry(encoder.into()).or_insert(0);
        *n += 1;
        if *n >= FAILURES {
            k.works.insert(encoder.into(), false);
            log::info!("{encoder} failed {FAILURES} times in a row; the processor is used from now on");
        }
    }

    /// Decoding this codec on the card did not work: it is not tried again.
    pub fn decoding(&self, codec: &str) -> bool {
        *self.known().works.get(&format!("decode:{codec}")).unwrap_or(&true)
    }

    pub fn decoding_failed(&self, codec: &str) {
        self.known().works.insert(format!("decode:{codec}"), false);
    }
}

/// A graphics card of this computer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub name: String,
    pub vendor: u32,
    pub memory_mb: u64,
}

impl Card {
    pub fn family(&self) -> Option<Family> {
        match self.vendor {
            0x10DE => Some(Family::Nvenc),
            0x1002 => Some(Family::Amf),
            0x8086 => Some(Family::Qsv),
            _ => None,
        }
    }
}

/// The real graphics cards, the one with the most memory of its own first.
pub fn cards() -> Vec<Card> {
    use windows::Win32::Graphics::Dxgi::*;
    let mut v = vec![];
    // SAFETY: plain enumeration; every interface is released by its wrapper.
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return v };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let end = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
            let c = Card { name: String::from_utf16_lossy(&d.Description[..end]).trim().to_string(), vendor: d.VendorId, memory_mb: d.DedicatedVideoMemory as u64 >> 20 };
            // one card can be listed once per driver
            if !v.contains(&c) {
                v.push(c);
            }
        }
    }
    v.sort_by_key(|c| std::cmp::Reverse(c.memory_mb));
    v
}

/// The family "Otomatik" means: the strongest card whose encoder works.
pub fn best_family(cards: &[Card], works: &[Family]) -> Family {
    cards.iter().filter_map(Card::family).find(|f| works.contains(f)).or_else(|| works.first().copied()).unwrap_or(Family::Cpu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_number_means_the_same_everywhere() {
        assert_eq!(own_number("libx264", 24.0), 24.0);
        assert!((own_number("h264_nvenc", 24.0) - 26.9).abs() < 1e-9);
        assert!((own_number("h264_nvenc", 23.0) - 26.0).abs() < 1e-9);
        assert_eq!(own_number("libsvtav1", 40.0), 63.0);
        assert!(own_number("av1_nvenc", 14.0) > 40.0);
        for e in ["h264_nvenc", "hevc_nvenc", "av1_nvenc", "h264_amf", "h264_amf+b", "hevc_amf", "libx265", "libsvtav1", "libaom-av1"] {
            let v: Vec<f64> = (10..40).map(|c| own_number(e, c as f64)).collect();
            assert!(v.is_sorted(), "{e}");
        }
    }

    #[test]
    fn whole_words_only() {
        assert!(has_word(" V....D h264_nvenc  NVIDIA NVENC", "h264_nvenc"));
        assert!(!has_word(" V....D h264_nvenc_old", "h264_nvenc"));
        assert!(has_word("libaom-av1", "libaom-av1"));
    }

    #[test]
    fn the_strongest_card_decides() {
        let c = |vendor, memory_mb| Card { name: String::new(), vendor, memory_mb };
        assert_eq!(best_family(&[c(0x10DE, 12000), c(0x1002, 512)], &[Family::Nvenc, Family::Amf, Family::Cpu]), Family::Nvenc);
        assert_eq!(best_family(&[c(0x10DE, 12000), c(0x1002, 512)], &[Family::Amf, Family::Cpu]), Family::Amf);
        assert_eq!(best_family(&[c(0x1414, 0)], &[Family::Cpu]), Family::Cpu);
    }
}
