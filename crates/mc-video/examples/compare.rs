//! Which arguments give the smallest file at the same look? `compare <video>...`
use std::path::{Path, PathBuf};
use mc_core::job::{Metadata, Preset};
use mc_video::command::{Decode, Picture, Rate, Recipe};
use mc_video::smart::Sampler;
use mc_video::{Control, Family, Tools, probe};

fn main() {
    let t = Tools { ffmpeg: "ffmpeg.exe".into(), ffprobe: "ffprobe.exe".into() };
    let c = Control::new();
    mc_video::proc::set_priority(mc_video::proc::Priority::High);
    let aq = "-rc-lookahead 32 -spatial-aq 1 -temporal-aq 1";
    let sets: Vec<(&str, String, Vec<f64>)> = vec![
        ("h264 qp p6", "-c:v h264_nvenc -preset p6 -rc constqp -b:v 0 -qp".into(), vec![22., 26., 30., 34.]),
        ("h264 qp p7 hq", "-c:v h264_nvenc -preset p7 -tune hq -rc constqp -b:v 0 -qp".into(), vec![22., 26., 30., 34.]),
        ("h264 cq", "-c:v h264_nvenc -preset p6 -tune hq -rc vbr -b:v 0 -cq".into(), vec![22., 26., 30., 34.]),
        ("h264 cq look", "-c:v h264_nvenc -preset p6 -tune hq -rc vbr -rc-lookahead 32 -b:v 0 -cq".into(), vec![22., 26., 30., 34.]),
        ("h264 cq tAQ", "-c:v h264_nvenc -preset p6 -tune hq -rc vbr -rc-lookahead 32 -temporal-aq 1 -b:v 0 -cq".into(), vec![22., 26., 30., 34.]),
        ("h264 cq AQ", format!("-c:v h264_nvenc -preset p6 -tune hq -rc vbr {aq} -b:v 0 -cq"), vec![22., 26., 30., 34.]),
        ("hevc qp p6", "-c:v hevc_nvenc -preset p6 -rc constqp -b:v 0 -qp".into(), vec![22., 26., 30., 34.]),
        ("hevc cq look", "-c:v hevc_nvenc -preset p6 -tune hq -rc vbr -rc-lookahead 32 -b:v 0 -cq".into(), vec![22., 26., 30., 34.]),
        ("hevc cq AQ", format!("-c:v hevc_nvenc -preset p6 -tune hq -rc vbr {aq} -b:v 0 -cq"), vec![22., 26., 30., 34.]),
        ("hevc uhq AQ", format!("-c:v hevc_nvenc -preset p6 -tune uhq -rc vbr {aq} -b:v 0 -cq"), vec![22., 26., 30., 34.]),
        ("hevc uhq qp", "-c:v hevc_nvenc -preset p6 -tune uhq -rc constqp -b:v 0 -qp".into(), vec![22., 26., 30., 34.]),
        ("av1 qp p6", "-c:v av1_nvenc -preset p6 -rc constqp -b:v 0 -qp".into(), vec![70., 100., 140., 180.]),
        ("av1 cq AQ", format!("-c:v av1_nvenc -preset p6 -tune hq -rc vbr {aq} -b:v 0 -cq"), vec![22., 29., 36., 43.]),
        ("x264 slow", "-c:v libx264 -preset slow -crf".into(), vec![18., 22., 26., 30.]),
        ("x264 fast", "-c:v libx264 -preset fast -crf".into(), vec![18., 22., 26., 30.]),
        ("x265 medium", "-c:v libx265 -preset medium -x265-params log-level=error -crf".into(), vec![20., 24., 28., 32.]),
        ("svt 6", "-c:v libsvtav1 -preset 6 -crf".into(), vec![24., 32., 42., 54.]),
        ("svt 8", "-c:v libsvtav1 -preset 8 -crf".into(), vec![24., 32., 42., 54.]),
    ];
    let only = std::env::var("ONLY").unwrap_or_default();
    for f in std::env::args().skip(1) {
        let src = PathBuf::from(&f);
        let i = probe(&t, &src, &c).unwrap();
        let v = i.video.clone().unwrap();
        println!("== {} {}x{} {:.1}s {:?} fps", src.file_name().unwrap().display(), v.w, v.h, i.seconds, v.fps);
        let picture = Picture::plan(&v, "libx264", Some(1920), None, true);
        let r = Recipe { encoder: "libx264", family: Family::Cpu, decode: Decode::Processor, rate: Rate::Quality(23.0), preset: Preset::Medium, amf_b: false, picture, sound: vec![], metadata: Metadata::Keep, trim: None };
        let s = Sampler::new(&t, &c, &r, &i, &v, &src, Path::new(&std::env::temp_dir())).unwrap();
        for (name, args, numbers) in &sets {
            if !name.contains(&only) { continue }
            let clock = std::time::Instant::now();
            let pts: Vec<(f64, f64, f64)> = numbers.iter().filter_map(|n| {
                let a: Vec<String> = args.split(' ').map(String::from).chain([n.to_string()]).collect();
                s.with(&a).map(|(q, k)| (*n, q, k)).map_err(|e| println!("{name}: {e}")).ok()
            }).collect();
            let at = |want: f64| pts.windows(2).find(|w| w[1].1 <= want || std::ptr::eq(&w[1], pts.last().unwrap())).map_or(f64::NAN, |w| {
                let k = (want - w[0].1) / (w[1].1 - w[0].1);
                (w[0].2.ln() * (1.0 - k) + w[1].2.ln() * k).exp()
            });
            print!("{name:14}");
            for (n, q, k) in &pts { print!(" {n:.0}:{q:5.1}/{k:6.0}k"); }
            println!(" | @50 {:6.0} @65 {:6.0} @80 {:6.0}  {:.0}s", at(50.0), at(65.0), at(80.0), clock.elapsed().as_secs_f64());
        }
    }
}
