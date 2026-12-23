//! `MediaCompressor.exe --cli <command>`: the engine of the window for scripts and AI agents, without a window (the
//! output contract is in cli_io.rs). Commands, options, fields and error codes are 1.x's, so scripts written for 1.x keep
//! working; new in 2.0 are `estimate`, `install-ffmpeg` and more options of `compress`.
//!
//! `run()` hands over to `from_env` before anything else: no window, no tray icon, no single-instance hand-over, no
//! update check. It works while the window is open. The window's settings are not used and nothing of them is changed.
//! Originals are never touched and nothing is ever overwritten from here.
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mc_core::config;
use mc_core::job::{Make, OnExists, Overrides, Settings, Trim};
use mc_core::kinds::{self, Filter, Kind};
use mc_core::names::{self, Where};
use mc_core::{profiles, target};
use mc_engine::{Engine, Plan, Status, Trouble, View};
use mc_video::encoders::Family;
use mc_video::{Control, Tools};
use serde_json::{Map, Value, json};

use crate::cli_io::{self, App, CliError, Command, Context, Fields, Opt};

const PROGRAM: &str = "MediaCompressor.exe";
const STEP: Duration = Duration::from_millis(100);
/// A file's percent lines come at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// Is this a command line run? Only with `--cli` as the very first argument: everything else starts the app.
pub fn requested(args: &[OsString]) -> bool {
    args.get(1).is_some_and(|a| a == "--cli")
}

/// The first thing `run()` does: `Some(exit code)` for a command line run, `None` to start the app as usual.
pub fn from_env() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().collect();
    if !requested(&args) {
        return None;
    }
    let rest: Vec<String> = args[2..].iter().map(|a| a.to_string_lossy().into_owned()).collect();
    Some(cli_io::main(&rest, &app()))
}

// ------------------------------------------------------------------------------------------------- the options

const PROFILE: &str = "Preset values for quality, codec and size limits (see the profiles command). balanced, fast and quality keep the look; \
whatsapp, email and discord fit the limits of those services; instagram, web and archive fit those uses.";
const LEVEL: &str = "Smart quality: every file is encoded as small as it can be while it looks this good, measured per file. small = smallest \
files, balanced = no visible difference in normal viewing, max = no visible difference side by side. Default: the profile's level. Giving --crf \
or --image-quality turns the measuring off and uses fixed numbers, as in 1.x.";

/// What `compress` and `estimate` share.
fn quality_options() -> Vec<Opt> {
    vec![
        Opt::choice("--profile", "NAME", PROFILE, profiles::BUILT_IN, "balanced"),
        Opt { default: None, ..Opt::choice("--level", "LEVEL", LEVEL, &["small", "balanced", "max"], "balanced") },
        Opt { default: None, ..Opt::choice("--codec", "CODEC", "Video codec. hevc and av1 are smaller, h264 plays everywhere. Default: the profile's codec.", &["h264", "hevc", "av1"], "h264") },
        Opt { default: None, ..Opt::integer("--crf", "N", "Fixed video quality on the x264 CRF scale, 0-51 (lower = better and bigger); it is mapped to each encoder's own scale.", 0, 51, 24) },
        Opt::text("--res", "SIZE", "Largest video edge: 720p (1280), 1080p (1920), 1440p (2560), 2160p (3840), original, or pixels from 240 to 7680. An upright video keeps its shape: 1080p makes it 1080 wide. Default: the profile's value."),
        Opt { default: None, ..Opt::number("--fps", "N", "Largest number of frames per second; slower videos stay as they are. Default: the original's.", 1.0, 240.0, 30.0) },
        Opt::text("--image-res", "SIZE", "Largest photo edge: original, or pixels from 100 to 10000 (1920, 2400, 3840 ...). Default: the profile's value."),
        Opt::text("--image-quality", "N", "Fixed photo quality 1-100, or auto. Default: auto."),
        Opt::choice("--gpu", "MODE", "Video encoder family. auto picks the best working GPU encoder and falls back to the CPU.", &["auto", "cpu", "nvenc", "amf", "qsv"], "auto"),
        Opt::flag("--remove-audio", "Drop the sound of videos."),
        Opt::text("--target-size", "SIZE", "Largest size of every output file: discord (10 MB), email (20 MB), whatsapp (64 MB), off, or a size such as 25MB, 8.5MB or 500KB (a bare number is MB). Bigger videos get a bit rate that fits and, when it is low, fewer pixels; photos lose quality first, then size. 1 MB = 1,000,000 bytes. Default: the profile's (off for the first three)."),
        Opt { default: None, ..Opt::choice("--image-format", "FORMAT", "Photo output format. original keeps each photo's format (HEIC, BMP, TIFF and a PNG without transparency become JPEG). Default: the profile's.", &["original", "jpeg", "webp", "avif", "jxl", "png"], "original") },
        Opt { default: None, ..Opt::choice("--audio-format", "FORMAT", "Format of sound files and of --make audio. Default: original.", &["original", "aac", "mp3", "opus"], "original") },
        Opt { default: None, ..Opt::choice("--make", "WHAT", "What videos become: video, audio (only the sound), gif or webp (moving pictures without sound). Default: video; an animated GIF becomes a small MP4.", &["video", "audio", "gif", "webp"], "video") },
        Opt::text("--trim", "START-END", "Keep only this part of videos and sounds, in seconds or as h:mm:ss, for example 5-20 or 1:05-2:10; an open end is allowed (90-)."),
        Opt { default: None, ..Opt::choice("--metadata", "MODE", "keep: EXIF, colour profile and capture date stay. strip-location: the place is removed, the rest stays. strip-all: everything but the colour profile is removed. Default: the profile's (keep for the first three).", &["keep", "strip-location", "strip-all"], "keep") },
        Opt::flag("--subfolders", "Also the files in subfolders of the given folders (the folder layout is kept in the output)."),
    ]
}

fn invalid(name: &str, what: &str, got: &str) -> CliError {
    CliError::usage("invalid_value", format!("Invalid value for {name}: {what} (got '{got}')"))
}

/// "1600", "1600px", "1080p", "original" -> config.json's word for it.
fn size(name: &str, text: &str, low: u32, high: u32) -> Result<String, CliError> {
    let t = text.trim().to_lowercase();
    if ["original", "orijinal", "none"].contains(&t.as_str()) {
        return Ok("Orijinal".into());
    }
    if name == "--res" && t.ends_with('p') && !t.ends_with("px") {
        return profiles::parse_res(&t).filter(|px| *px >= 854).map(|_| t.clone()).ok_or_else(|| invalid(name, "use 720p, 1080p, 1440p, 2160p, original or pixels", text));
    }
    match t.trim_end_matches("px").parse::<u32>() {
        Ok(px) if (low..=high).contains(&px) => Ok(format!("{px}px")),
        _ => Err(invalid(name, &format!("use a named size, original, or pixels from {low} to {high}"), text)),
    }
}

/// "75", "1:05", "1:02:03.5" -> seconds.
fn moment(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    let mut s = 0.0;
    if parts.len() > 3 {
        return None;
    }
    for p in parts {
        s = s * 60.0 + p.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)?;
    }
    Some(s)
}

/// "5-20", "90-", "-30": start and end (None = to the end).
fn part(text: &str) -> Result<(f64, Option<f64>), CliError> {
    let bad = || invalid("--trim", "use START-END in seconds or h:mm:ss, such as 5-20, 1:05-2:10 or 90-", text);
    let (a, b) = text.split_once('-').ok_or_else(bad)?;
    let start = if a.trim().is_empty() { 0.0 } else { moment(a).ok_or_else(bad)? };
    let end = if b.trim().is_empty() { None } else { Some(moment(b).ok_or_else(bad)?) };
    if end.is_some_and(|e| e <= start) || (start == 0.0 && end.is_none()) { Err(bad()) } else { Ok((start, end)) }
}

struct Wish {
    settings: Settings,
    make: Option<Make>,
    trim: Option<(f64, Option<f64>)>,
    echo: Fields,
}

/// The options over the preset, checked before anything is read.
fn wish(ctx: &Context) -> Result<Wish, CliError> {
    let given = |k: &str| ctx.opts.get(k).is_some_and(|v| !v.is_null());
    let profile = ctx.text("profile");
    let mut m: Map<String, Value> = config::defaults();
    m.extend(profiles::values(profile).unwrap_or_default());
    let mut put = |k: &str, v: Value| drop(m.insert(k.into(), v));
    for (opt, key) in [("codec", "codec"), ("fps", "fps"), ("image_format", "image_format"), ("audio_format", "audio_format"), ("gpu", "gpu_mode")] {
        if given(opt) {
            put(key, ctx.opts[opt].clone());
        }
    }
    if given("level") {
        put("quality_level", ctx.opts["level"].clone());
    }
    let mut manual = false;
    if given("crf") {
        manual = true;
        put("crf", ctx.opts["crf"].clone());
    }
    if given("image_quality") && !ctx.text("image_quality").trim().eq_ignore_ascii_case("auto") {
        let text = ctx.text("image_quality");
        let q = text.trim().parse::<u8>().ok().filter(|q| (1..=100).contains(q)).ok_or_else(|| invalid("--image-quality", "use a whole number from 1 to 100, or auto", text))?;
        manual = true;
        put("image_quality", q.into());
        put("image_quality_auto", false.into());
    }
    if manual {
        if given("level") {
            return Err(CliError::usage("invalid_value", "--level cannot be used together with --crf or --image-quality: they turn the measured quality off"));
        }
        put("quality_mode", "manual".into());
    }
    if given("res") {
        put("video_res", size("--res", ctx.text("res"), 240, 7680)?.into());
    }
    if given("image_res") {
        put("image_res", size("--image-res", ctx.text("image_res"), 100, 10_000)?.into());
    }
    if given("target_size") {
        let text = ctx.text("target_size");
        let off = ["off", "none", "0"].contains(&text.trim().to_lowercase().as_str());
        let word = target::normalize(text);
        if !off && target::target_bytes(&word).is_none() {
            return Err(invalid("--target-size", "use discord, email, whatsapp, off, or a size such as 25MB, 8.5MB or 500KB", text));
        }
        put("target_size", word.into());
    }
    if given("metadata") {
        put("metadata", match ctx.text("metadata") { "strip-location" => "strip_gps", "strip-all" => "strip_all", _ => "keep" }.into());
    }
    put("remove_audio", ctx.flag("remove_audio").into());
    let settings = Settings::from_map(&m);
    let make = given("make").then(|| Make::parse(ctx.text("make"))).flatten();
    let trim = given("trim").then(|| part(ctx.text("trim"))).transpose()?;
    let label = |k: &str| { let v = m[k].as_str().unwrap_or(""); if v == "Orijinal" { "original".to_string() } else { v.trim_end_matches("px").to_string() } };
    let echo = Fields::new()
        .with("profile", profile)
        .with("quality", settings.mode.word())
        .with("level", if manual { Value::Null } else { settings.level.word().into() })
        .with("codec", settings.codec.word())
        .with("crf", if manual { settings.crf.into() } else { Value::Null })
        .with("res", label("video_res"))
        .with("video_max_edge", settings.video_edge)
        .with("fps", settings.fps)
        .with("image_res", label("image_res"))
        .with("image_max_size", settings.image_edge)
        .with("image_quality", if settings.image_quality == 0 || !manual { "auto".into() } else { json!(settings.image_quality) })
        .with("image_format", settings.image_format.word())
        .with("audio_bitrate", format!("{}k", settings.audio_kbps))
        .with("audio_format", settings.audio_format.word())
        .with("remove_audio", settings.remove_audio)
        .with("make", make.unwrap_or_default().word())
        .with("subfolders", ctx.flag("subfolders"))
        .with("gpu", settings.gpu.clone())
        .with("target_size", m["target_size"].clone())
        .with("target_bytes", settings.target_bytes)
        .with("metadata", match settings.metadata.word() { "strip_gps" => "strip-location", "strip_all" => "strip-all", _ => "keep" });
    Ok(Wish { settings, make, trim, echo })
}

// ------------------------------------------------------------------------------------------------- the engine

/// An engine with a folder of its own; both end with it.
struct Desk {
    engine: Arc<Engine>,
    temp: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.engine.shut_down();
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.temp).is_ok() || !self.temp.exists() {
                break;
            }
            std::thread::sleep(STEP);
        }
    }
}

fn desk(settings: &Settings, guess: bool) -> Desk {
    let temp = config::data_dir().join(format!("cli-{}", std::process::id()));
    Desk { engine: Engine::new(temp.clone(), settings.clone(), guess, Box::new(|_| {})), temp }
}

fn find_tools() -> Option<Tools> {
    let exe = std::env::current_exe().ok();
    mc_video::ffmpeg::find(&config::data_dir(), &config::legacy_data_dir(), exe.as_deref().and_then(Path::parent))
}

fn no_ffmpeg() -> CliError {
    CliError::job("ffmpeg_missing", "FFmpeg was not found, and videos and sounds need it. Run '--cli install-ffmpeg', put ffmpeg on PATH, or open MediaCompressor once and click Download FFmpeg.")
}

/// A trouble's word -> a sentence.
fn sentence(t: &Trouble) -> String {
    let s = match t.key {
        "disk_full" => "The disk is full.",
        "no_access" => "Windows does not allow reading or writing here.",
        "gone" => "The file is not there any more.",
        "in_use" => "Another program is using the file.",
        "damaged" => "The file is damaged or not what its name says.",
        "no_folder" => "The output folder could not be made.",
        "too_big" => "The picture has too many pixels.",
        "no_length" => "The length of the video could not be read.",
        "limit_too_small" => "The size limit is too small for this length.",
        "limit_missed" => "It could not be made as small as the limit.",
        "no_ffmpeg" => "FFmpeg was not found.",
        _ => "Encoding failed.",
    };
    if t.detail.is_empty() { s.into() } else { format!("{s} ({})", t.detail) }
}

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Image => "image",
        Kind::Video => "video",
        Kind::Audio => "audio",
    }
}

fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

/// Size before and after, in the words of 1.x.
fn savings(f: &mut Fields, before: u64, after: u64) {
    f.set("input_bytes", before);
    f.set("output_bytes", after);
    f.set("saved_bytes", before as i64 - after as i64);
    let ratio = (before > 0).then(|| after as f64 / before as f64);
    f.set("ratio", ratio.map(|r| round(r, 4)));
    f.set("saved_percent", ratio.map(|r| round((1.0 - r) * 100.0, 1)));
}

struct Given {
    files: Vec<PathBuf>,
    sources: Vec<PathBuf>,
    /// Files of a type that is not taken.
    unsupported: Vec<PathBuf>,
    warnings: Vec<String>,
}

fn sources(ctx: &Context) -> Result<Vec<PathBuf>, CliError> {
    let all: Vec<PathBuf> = ctx.args.iter().map(|a| std::path::absolute(a).unwrap_or_else(|_| a.into())).collect();
    let missing: Vec<String> = all.iter().filter(|p| !p.exists()).map(|p| p.display().to_string()).collect();
    match missing.first() {
        Some(first) => Err(CliError::usage("path_not_found", format!("Path not found: {first}")).with("missing", missing.clone())),
        None => Ok(all),
    }
}

fn collect(ctx: &Context, sources: Vec<PathBuf>, out: Option<&Path>) -> Given {
    let files = names::collect(&sources, out, Filter::All, ctx.flag("subfolders"));
    let unsupported = sources.iter().filter(|p| p.is_file() && kinds::kind_of(p).is_none()).cloned().collect();
    Given { files, unsupported, sources, warnings: vec![] }
}

fn unsupported(p: &Path) -> Value {
    json!({"input": p, "kind": null, "status": "skipped", "reason": "unsupported_type"})
}

/// Finds ffmpeg when it is needed, and says in `echo` which encoder family will work.
fn prepare(ctx: &Context, desk: &Desk, g: &mut Given, echo: &mut Fields, wish: &str) -> Result<(), CliError> {
    let films = g.files.iter().filter(|p| kinds::kind_of(p).is_some_and(|k| k != Kind::Image)).count();
    if films == 0 {
        return Ok(());
    }
    let tools = find_tools().ok_or_else(|| no_ffmpeg().with("videos", films))?;
    desk.engine.set_tools(Some(tools));
    if g.files.iter().any(|p| kinds::kind_of(p) == Some(Kind::Video)) {
        ctx.progress(Fields::new().with("stage", "prepare").with("message", "Detecting video encoders"));
        let f = desk.engine.family(wish);
        if wish != "auto" && f.word() != wish {
            g.warnings.push(format!("--gpu {wish} is not available on this PC; {} is used instead.", f.word()));
        }
        echo.set("gpu_family", f.word());
    }
    Ok(())
}

/// The exceptions of all files: what videos become and which part is kept.
fn exceptions(ctx: &Context, desk: &Desk, ids: &[u64], w: &Wish) -> Result<(), CliError> {
    if let Some(make) = w.make {
        desk.engine.set_overrides(ids, |o| o.make = Some(make));
    }
    let Some((start, end)) = w.trim else { return Ok(()) };
    for id in ids {
        // the length must be known first
        let total = loop {
            match desk.engine.item(*id) {
                Some(i) if i.kind == Kind::Image => break None,
                Some(i) => match i.look {
                    mc_engine::Look::Is(f) => break Some(f.seconds),
                    mc_engine::Look::Bad(_) => break None,
                    _ => {}
                },
                None => break None,
            }
            ctx.sleep(STEP)?;
        };
        let Some(total) = total.filter(|t| *t > start) else { continue };
        let t = Trim { start, end: end.unwrap_or(total).min(total), total };
        desk.engine.set_overrides(&[*id], |o: &mut Overrides| o.trim = Some(t));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------- compress

fn record(v: &View) -> Fields {
    let mut f = Fields::new().with("input", v.path.display().to_string()).with("kind", kind_word(v.kind));
    match v.status {
        Status::Done | Status::Kept => {
            let o = v.outcome.clone();
            f.set("status", "ok");
            f.set("output", o.as_ref().map(|o| o.path.display().to_string()));
            savings(&mut f, v.bytes, o.as_ref().map_or(v.bytes, |o| o.bytes));
            f.set("seconds", round(o.as_ref().map_or(0.0, |o| o.took), 2));
            if let Some(o) = o {
                f.set("width", o.w);
                f.set("height", o.h);
                if let Some((codec, encoder)) = o.how.split_once(' ') {
                    f.set("method", format!("{} ({})", codec.to_uppercase(), encoder.to_uppercase()));
                    f.set("encoder", encoder);
                } else {
                    f.set("method", o.how.clone());
                }
                if let Some(s) = o.score {
                    f.set("score", round(s, 1));
                }
                if !o.notes.is_empty() {
                    f.set("notes", o.notes.clone());
                }
            }
            f.set("kept_original", v.status == Status::Kept);
        }
        Status::Skipped => {
            f.set("status", "skipped");
            f.set("reason", "output_exists");
            if let Some(o) = &v.outcome {
                f.set("output", o.path.display().to_string());
            }
        }
        Status::Failed => {
            f.set("status", "failed");
            f.set("error", v.trouble.as_ref().map_or_else(|| "Encoding failed.".into(), sentence));
            f.set("error_code", v.trouble.as_ref().map_or("failed", |t| t.key));
        }
        _ => f.set("status", "cancelled"),
    }
    f
}

fn count(records: &[Value], status: &str) -> usize {
    records.iter().filter(|r| r["status"] == status).count()
}

fn totals(records: &[Value], seconds: f64) -> Value {
    let sum = |k: &str| records.iter().filter_map(|r| r[k].as_u64()).sum::<u64>();
    let mut f = Fields::new().with("files", records.len());
    for s in ["ok", "skipped", "failed", "cancelled"] {
        f.set(s, count(records, s));
    }
    savings(&mut f, sum("input_bytes"), sum("output_bytes"));
    f.set("seconds", round(seconds, 2));
    f.into_value()
}

fn default_output() -> PathBuf {
    let word = if crate::lang::windows_turkish() { "sıkıştırılmış" } else { "compressed" };
    let base = if mc_core::config::is_isolated() { Some(mc_core::config::data_dir()) } else { crate::system::desktop() };
    base.unwrap_or_default().join(word)
}

fn overall(run: Option<&mc_engine::RunView>) -> Fields {
    let (done, left) = run.map_or((1.0, Some(0.0)), |r| (r.done, r.left));
    Fields::new().with("overall_percent", round(done * 100.0, 1)).with("overall_eta_seconds", left.map(|l| l.max(0.0).round() as u64))
}

fn compress(ctx: &Context) -> Result<Fields, CliError> {
    let w = wish(ctx)?;
    let all = sources(ctx)?;
    let beside = ctx.flag("beside");
    let given_out = ctx.text("out");
    if beside && !given_out.is_empty() {
        return Err(CliError::usage("invalid_value", "--beside and --out cannot be used together"));
    }
    let out = if given_out.is_empty() { default_output() } else { std::path::absolute(given_out).unwrap_or_else(|_| given_out.into()) };
    if !beside {
        if out.is_file() {
            return Err(CliError::usage("invalid_value", format!("--out must be a folder, but a file has that name: {}", out.display())));
        }
        let folder = |p: &PathBuf| if p.is_dir() { p.clone() } else { p.parent().map(Path::to_path_buf).unwrap_or_default() };
        if let Some(clash) = all.iter().map(folder).find(|f| names::key(f) == names::key(&out)) {
            return Err(CliError::usage(
                "output_is_input",
                format!("--out must not be a source folder ({}): every output would land on its own source. Choose another folder, or use --beside.", clash.display()),
            ));
        }
    }
    let mut echo = w.echo.clone();
    let mut g = collect(ctx, all, (!beside).then_some(out.as_path()));
    let out_text = if beside { Value::Null } else { json!(out) };
    let skipped: Vec<Value> = g.unsupported.iter().map(|p| unsupported(p)).collect();
    if g.files.is_empty() {
        return Err(CliError::job("no_files", "No supported photo, video or sound files were found in the given paths.")
            .with("output_dir", out_text).with("settings", echo.into_value()).with("files", skipped.clone()).with("totals", totals(&skipped, 0.0)));
    }
    let desk = desk(&w.settings, false);
    prepare(ctx, &desk, &mut g, &mut echo, &w.settings.gpu)?;
    if !beside && let Err(e) = std::fs::create_dir_all(&out) {
        return Err(CliError::job("output_dir_failed", format!("Could not create the output folder {}: {e}", out.display())).with("output_dir", out_text));
    }
    let ids = desk.engine.add(&g.files, Filter::All, false, None);
    exceptions(ctx, &desk, &ids, &w)?;
    let bytes: u64 = g.files.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
    let of = |k: Kind| g.files.iter().filter(|p| kinds::kind_of(p) == Some(k)).count();
    ctx.progress(
        Fields::new().with("stage", "start").with("total", ids.len()).with("total_bytes", bytes).with("images", of(Kind::Image)).with("videos", of(Kind::Video)).with("audio", of(Kind::Audio)).with("output_dir", out_text.clone()),
    );
    let suffix = if ctx.text("suffix").is_empty() { " - small".to_string() } else { ctx.text("suffix").to_string() };
    if suffix.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(invalid("--suffix", "characters that a file name cannot have", &suffix));
    }
    let place = if beside { Where::Beside { suffix: suffix.clone() } } else { Where::Folder { dir: out.clone(), root: names::common_root(&g.sources) } };
    let on_exists = if ctx.text("on_exists") == "rename" { OnExists::Rename } else { OnExists::Skip };
    let began = Instant::now();
    desk.engine.start(Plan { place, suffix, on_exists, keep_dates: !ctx.flag("new_dates"), only: None, settings: None });
    let (views, cancelled) = follow(ctx, &desk, &ids);
    let mut records: Vec<Value> = views.iter().map(|v| record(v).into_value()).collect();
    records.extend(skipped);
    let t = totals(&records, began.elapsed().as_secs_f64());
    let failed = count(&records, "failed");
    let n = records.len();
    let mut f = Fields::new().with("output_dir", out_text).with("settings", echo.into_value()).with("files", records).with("totals", t);
    if !g.warnings.is_empty() {
        f.set("warnings", g.warnings);
    }
    if cancelled {
        return Err(carry(CliError::cancelled(), f));
    }
    if failed > 0 {
        return Err(carry(CliError::job("files_failed", format!("{failed} of {n} file(s) failed; see files[].error.")), f));
    }
    Ok(f)
}

/// An error line with the fields of the result.
fn carry(mut e: CliError, f: Fields) -> CliError {
    if let Value::Object(m) = f.into_value() {
        for (k, v) in m {
            e = e.with(&k, v);
        }
    }
    e
}

/// Writes progress lines until the run is over; the files as they ended, and whether it was cancelled.
fn follow(ctx: &Context, desk: &Desk, ids: &[u64]) -> (Vec<View>, bool) {
    let number: HashMap<u64, usize> = ids.iter().enumerate().map(|(n, id)| (*id, n + 1)).collect();
    let mut known: HashMap<u64, View> = HashMap::new();
    let mut told: HashMap<u64, Instant> = HashMap::new();
    let (mut since, mut cancelled) = (0, false);
    loop {
        let running = desk.engine.is_running();
        let c = desk.engine.changes(since);
        since = c.rev;
        let line = |stage: &str, v: &View| {
            let mut f = Fields::new().with("stage", stage).with("index", number.get(&v.id).copied()).with("total", ids.len()).with("file", v.path.display().to_string()).with("kind", kind_word(v.kind));
            if stage == "file_progress" {
                f.set("percent", round(v.done * 100.0, 1));
                f.set("eta_seconds", v.left.map(|l| l.max(0.0).round() as u64));
            }
            f
        };
        for v in c.items {
            let before = known.get(&v.id).map_or(Status::Waiting, |o| o.status);
            if before == Status::Waiting && v.status != Status::Waiting && v.status != Status::Stopped {
                let mut f = line("file_start", &v);
                f.extend(overall(c.run.as_ref()));
                ctx.progress(f);
            }
            if v.status == Status::Working && v.kind != Kind::Image && told.get(&v.id).is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                told.insert(v.id, Instant::now());
                let mut f = line("file_progress", &v);
                f.extend(overall(c.run.as_ref()));
                ctx.progress(f);
            }
            if !before.is_over() && v.status.is_over() {
                let mut f = line("file_done", &v);
                if let Value::Object(m) = record(&v).into_value() {
                    m.into_iter().filter(|(k, _)| k != "input" && k != "kind").for_each(|(k, v)| f.set(&k, v));
                }
                f.extend(overall(c.run.as_ref()));
                ctx.progress(f);
            }
            known.insert(v.id, v);
        }
        if !running {
            break;
        }
        // nobody listens any more and no file gets the result: then there is nobody to work for
        if !cancelled && (ctx.check().is_err() || !(ctx.output_alive() || ctx.has_result_file())) {
            cancelled = true;
            desk.engine.stop();
        }
        std::thread::sleep(STEP);
    }
    ctx.finishing();
    (ids.iter().filter_map(|id| known.remove(id)).collect(), cancelled)
}

// ------------------------------------------------------------------------------------------------- estimate

fn estimate(ctx: &Context) -> Result<Fields, CliError> {
    let w = wish(ctx)?;
    let mut g = collect(ctx, sources(ctx)?, None);
    let mut echo = w.echo.clone();
    let skipped: Vec<Value> = g.unsupported.iter().map(|p| unsupported(p)).collect();
    if g.files.is_empty() {
        return Err(CliError::job("no_files", "No supported photo, video or sound files were found in the given paths.").with("files", skipped));
    }
    let desk = desk(&w.settings, w.trim.is_none() && w.make.is_none());
    prepare(ctx, &desk, &mut g, &mut echo, &w.settings.gpu)?;
    let ids = desk.engine.add(&g.files, Filter::All, false, None);
    exceptions(ctx, &desk, &ids, &w)?;
    desk.engine.apply(w.settings.clone(), true);
    let began = Instant::now();
    let mut open: Vec<u64> = ids.clone();
    let mut records: HashMap<u64, Value> = HashMap::new();
    while !open.is_empty() {
        ctx.check()?;
        open.retain(|id| {
            let Some(i) = desk.engine.item(*id) else { return false };
            let mut f = Fields::new().with("input", i.path.display().to_string()).with("kind", kind_word(i.kind));
            match (i.guess_for(&w.settings), &i.look) {
                (Some(g), _) if !g.failed => {
                    f.set("status", "ok");
                    savings(&mut f, i.bytes, if g.keep { i.bytes } else { g.bytes });
                    f.set("score", g.score.map(|s| round(s, 1)));
                    f.set("kept_original", g.keep);
                }
                (_, mc_engine::Look::Bad(t)) => {
                    f.set("status", "failed");
                    f.set("error", sentence(t));
                }
                (_, mc_engine::Look::Is(x)) if x.offline => {
                    f.set("status", "skipped");
                    f.set("reason", "offline");
                }
                (Some(_), _) => {
                    f.set("status", "failed");
                    f.set("error", "It could not be estimated.");
                }
                _ => return true,
            }
            let v = f.into_value();
            let mut line = Fields::new().with("stage", "file_done").with("index", records.len() + 1).with("total", ids.len()).with("file", v["input"].clone());
            if let Value::Object(m) = &v {
                m.iter().filter(|(k, _)| *k != "input").for_each(|(k, v)| line.set(k, v.clone()));
            }
            ctx.progress(line);
            records.insert(*id, v);
            false
        });
        ctx.sleep(STEP)?;
    }
    let mut files: Vec<Value> = ids.iter().filter_map(|id| records.remove(id)).collect();
    files.extend(skipped);
    let t = totals(&files, began.elapsed().as_secs_f64());
    let mut f = Fields::new().with("settings", echo.into_value()).with("files", files).with("totals", t);
    if !g.warnings.is_empty() {
        f.set("warnings", g.warnings);
    }
    Ok(f)
}

// ------------------------------------------------------------------------------------------------- probe

fn probe(ctx: &Context) -> Result<Fields, CliError> {
    let path = std::path::absolute(&ctx.args[0]).unwrap_or_else(|_| ctx.args[0].clone().into());
    if !path.exists() {
        return Err(CliError::usage("path_not_found", format!("File not found: {}", path.display())));
    }
    if path.is_dir() {
        return Err(CliError::usage("invalid_value", format!("probe needs a file, not a folder: {}", path.display())));
    }
    let bytes = path.metadata().map_or(0, |m| m.len());
    let kind = kinds::kind_of(&path);
    let mut f = Fields::new().with("file", path.display().to_string()).with("size_bytes", bytes).with("supported", kind.is_some());
    if kind == Some(Kind::Image) {
        let failed = |e: String| CliError::job("probe_failed", format!("Could not read the image: {e}"));
        let file = std::fs::read(&path).map_err(|e| failed(e.to_string()))?;
        let (w, h) = mc_image::dimensions(&file).ok_or_else(|| failed("unknown format".into()))?;
        f.set("kind", "image");
        f.set("format", mc_image::format_name(&file).unwrap_or("unknown").to_uppercase());
        f.set("width", w);
        f.set("height", h);
        return Ok(f);
    }
    let tools = find_tools().ok_or_else(no_ffmpeg)?;
    let i = mc_video::probe::probe(&tools, &path, &Control::new()).map_err(|_| CliError::job("probe_failed", "FFmpeg could not read any audio or video stream from this file."))?;
    let known = i.seconds > 0.0;
    f.set("kind", if i.video.is_some() { "video" } else if i.audio.is_empty() { "other" } else { "audio" });
    f.set("duration_seconds", known.then(|| round(i.seconds, 3)));
    f.set("bit_rate", known.then(|| (bytes as f64 * 8.0 / i.seconds) as u64));
    f.set("video", i.video.as_ref().map(|v| {
        let (w, h) = v.shown();
        json!({"codec": v.codec, "width": w, "height": h, "fps": v.fps.map(|f| round(f, 3)), "pix_fmt": v.pix_fmt, "rotated": v.turned(), "hdr": v.hdr})
    }));
    f.set("audio", i.audio.iter().map(|a| json!({"codec": a.codec, "channels": a.channels})).collect::<Vec<_>>());
    f.set("subtitles", i.subtitles.iter().map(|(_, c)| json!({"codec": c})).collect::<Vec<_>>());
    f.set("streams", usize::from(i.video.is_some()) + i.audio.len() + i.subtitles.len());
    Ok(f)
}

// ------------------------------------------------------------------------------------------------- profiles, encoders, ffmpeg

fn list_profiles(_: &Context) -> Result<Fields, CliError> {
    let label = |id: &str| match id {
        "balanced" => "Balanced",
        "fast" => "Small File",
        "quality" => "Best Quality",
        "whatsapp" => "WhatsApp",
        "email" => "E-mail",
        "discord" => "Discord",
        "instagram" => "Instagram",
        "web" => "Web Page",
        _ => "Archive",
    };
    let rows: Vec<Value> = profiles::BUILT_IN.iter().map(|id| {
        let m = profiles::values(id).unwrap_or_default();
        let s = Settings::from_map(&m);
        let name = |k: &str| m[k].as_str().map(|v| if v == "Orijinal" { "original".into() } else { v.trim_end_matches("px").to_string() });
        json!({
            "name": id, "label": label(id), "default": *id == "balanced", "quality": s.mode.word(), "level": s.level.word(), "codec": s.codec.word(), "crf": s.crf,
            "res": name("video_res"), "video_max_edge": s.video_edge, "image_res": name("image_res"), "image_max_size": s.image_edge, "image_quality": "auto",
            "image_format": s.image_format.word(), "audio_bitrate": format!("{}k", s.audio_kbps), "fps": s.fps, "target_size": m["target_size"], "metadata": m["metadata"], "gpu": "auto",
        })
    }).collect();
    Ok(Fields::new().with("profiles", rows).with("notes", vec![
        "quality smart: every file is measured and made as small as the level allows; crf is only used with --crf (fixed quality).",
        "Nothing is ever enlarged: the sizes only limit bigger sources.",
    ]))
}

fn encoders(_: &Context) -> Result<Fields, CliError> {
    use mc_core::job::Codec;
    let tools = find_tools().ok_or_else(no_ffmpeg)?;
    let e = mc_video::encoders::Encoders::new(tools.clone());
    let (cards, works) = (mc_video::encoders::cards(), e.families());
    let auto = mc_video::encoders::best_family(&cards, &works);
    let gpu = [Family::Nvenc, Family::Amf, Family::Qsv];
    let rows: Vec<Value> = gpu.iter().flat_map(|f| Codec::ALL.iter().map(move |c| (*f, *c))).map(|(f, c)| {
        json!({"family": f.word(), "codec": c.word(), "encoder": mc_video::encoders::name(f, c), "available": works.contains(&f) && e.encoder(f, c).is_some()})
    }).collect();
    let cpu = |n: &'static str| e.listed(n).then_some(n);
    Ok(Fields::new()
        .with("ffmpeg", tools.ffmpeg.display().to_string())
        .with("auto", auto.word())
        .with("auto_gpu", cards.iter().find(|c| c.family() == Some(auto)).map(|c| c.name.clone()))
        .with("families", works.iter().map(|f| f.word()).collect::<Vec<_>>())
        .with("gpus", cards.iter().map(|c| json!({"name": c.name, "vendor": c.family().map(Family::maker)})).collect::<Vec<_>>())
        .with("encoders", rows)
        .with("cpu_encoders", json!({"h264": cpu("libx264"), "hevc": cpu("libx265"), "av1": e.cpu_av1()})))
}

fn install_ffmpeg(ctx: &Context) -> Result<Fields, CliError> {
    if let Some(t) = find_tools() {
        return Ok(Fields::new().with("ffmpeg", t.ffmpeg.display().to_string()).with("installed", false).with("message", "FFmpeg is already there."));
    }
    let control = Control::new();
    let last = std::cell::Cell::new(-1.0);
    let r = mc_video::ffmpeg::download(&config::data_dir(), &control, &mut |done| {
        if ctx.check().is_err() {
            control.stop();
        }
        if done - last.get() >= 0.01 {
            last.set(done);
            ctx.progress(Fields::new().with("stage", "download").with("percent", round(done * 100.0, 1)));
        }
    });
    match r {
        Ok(t) => Ok(Fields::new().with("ffmpeg", t.ffmpeg.display().to_string()).with("installed", true)),
        Err(mc_video::ffmpeg::Trouble::Stopped) => Err(CliError::cancelled()),
        Err(e) => Err(CliError::job("ffmpeg_download_failed", format!("FFmpeg could not be downloaded: {e}"))),
    }
}

// ------------------------------------------------------------------------------------------------- the table

fn app() -> App {
    let p = PROGRAM;
    let mut options = vec![
        Opt::text("--out", "FOLDER", "Output folder (created if missing; it must not be the folder of a source). Default: a 'compressed' folder on the Desktop, named in the system language."),
        Opt::flag("--beside", "Write every result next to its original instead, with --suffix added to the name."),
        Opt::text("--suffix", "TEXT", "What --beside adds to the names. Default: ' - small'."),
        Opt::choice("--on-exists", "WHAT", "A result with that name is already there: skip the file, or rename = write 'name (2)'.", &["skip", "rename"], "skip"),
        Opt::flag("--new-dates", "Give the results today's date instead of the originals' dates."),
    ];
    options.splice(0..0, quality_options());
    let compress = Command {
        arguments: "<file-or-folder>...",
        arguments_help: "Photos (jpg, png, webp, heic, avif, jxl, tiff, bmp ...), videos (mp4, mov, mkv, avi, webm, gif ...) and sounds (mp3, wav, flac, m4a, ogg, opus ...).",
        min_args: 1,
        max_args: None,
        options,
        examples: vec![
            format!("{p} --cli compress \"D:\\Videos\\clip.mp4\" --out \"D:\\Small\""),
            format!("{p} --cli compress \"D:\\Phone\" --subfolders --level max --codec hevc --out \"D:\\Small\""),
            format!("{p} --cli compress \"D:\\Videos\\clip.mp4\" --target-size discord --metadata strip-location"),
            format!("{p} --cli compress \"D:\\Photos\" --image-format webp --target-size 500KB --out \"D:\\Web\""),
            format!("{p} --cli compress talk.mp4 --make audio --audio-format mp3 --trim 1:05-12:30 --beside"),
            format!("{p} --cli compress a.mov b.jpg --crf 26 --res 1080p --gpu auto --result result.json"),
        ],
        result: "Progress lines (event=progress) by stage: prepare, start, file_start, file_progress (percent, eta_seconds), file_done; each also carries \
overall_percent and overall_eta_seconds. Result: output_dir (null with --beside), settings, files[] (input, output, kind, status ok|skipped|failed|cancelled, input_bytes, \
output_bytes, saved_bytes, ratio = output/input, saved_percent, seconds, width, height, method, encoder (videos), score (measured likeness, 100 = the same), kept_original (it could not \
get smaller), notes; skipped: reason; failed: error, error_code), totals, optional warnings. If any file failed: ok=false, error.code files_failed, with the same fields.",
        ..Command::new("compress", "Compress photos, videos and sounds (files and/or folders) with the same engine as the window.", compress)
    };
    let estimate = Command {
        arguments: "<file-or-folder>...",
        arguments_help: "As with compress.",
        min_args: 1,
        max_args: None,
        options: quality_options(),
        examples: vec![format!("{p} --cli estimate \"D:\\Phone\" --subfolders --codec av1")],
        result: "settings, files[] (input, kind, status, input_bytes, output_bytes (expected), saved_percent, score, kept_original), totals. Nothing is written.",
        ..Command::new("estimate", "Say how small files would become with these options, without writing anything.", estimate)
    };
    let probe = Command {
        arguments: "<file>",
        min_args: 1,
        max_args: Some(1),
        examples: vec![format!("{p} --cli probe \"D:\\Videos\\clip.mp4\""), format!("{p} --cli probe photo.heic")],
        result: "file, size_bytes, kind (video|audio|image|other), supported (compress accepts it). Videos: duration_seconds, bit_rate (bits per second, whole file), video {codec, width, \
height, fps, pix_fmt, rotated, hdr}, audio[] {codec, channels}, subtitles[] {codec}, streams. Images: format, width, height.",
        ..Command::new("probe", "Show what a media file contains: duration, codec, resolution, bit rate, size.", probe)
    };
    let profiles = Command {
        examples: vec![format!("{p} --cli profiles")],
        result: "profiles[] {name, label, default, quality, level, codec, crf, res, video_max_edge, image_res, image_max_size, image_quality, image_format, audio_bitrate, fps, target_size, metadata, gpu}, notes.",
        ..Command::new("profiles", "List the presets with their exact settings.", list_profiles)
    };
    let encoders = Command {
        examples: vec![format!("{p} --cli encoders")],
        result: "ffmpeg (path), auto (family that --gpu auto uses), auto_gpu, families (working families, cpu last), gpus[] {name, vendor}, encoders[] {family, codec, encoder, available}, cpu_encoders {h264, hevc, av1}.",
        ..Command::new("encoders", "List the video encoders that work on this PC (GPU and CPU).", encoders)
    };
    let install = Command {
        examples: vec![format!("{p} --cli install-ffmpeg")],
        result: "ffmpeg (path), installed (false when it was there already).",
        ..Command::new("install-ffmpeg", "Download FFmpeg into the app's own folder (once; its checksum is verified). Only videos and sounds need it.", install_ffmpeg)
    };
    App {
        name: "MediaCompressor",
        version: env!("CARGO_PKG_VERSION"),
        program: PROGRAM,
        description: "MediaCompressor makes photos, videos and sounds smaller without a visible difference. This command line runs the same engine as the window, without opening a window.",
        commands: vec![compress, estimate, probe, profiles, encoders, install],
        notes: vec![
            "Relative paths are resolved against the current folder.",
            "compress never overwrites and never changes an original: a file whose output already exists is skipped (status skipped, reason output_exists).",
            "Two inputs never share one output name: when they would (a.png and a.jpg both becoming a.jpg), the second gets another name; files[].output shows it.",
            "Videos and sounds need FFmpeg (found on PATH, or in the app's own folder: install-ffmpeg); photos do not.",
            "Options given on the command line override the chosen profile; settings saved in the window are not used.",
            "From cmd.exe use 'start /wait' (or pipe the output) so the shell waits for the result and the exit code.",
            "To stop a running command, end the process you started (or press Ctrl+C in a terminal): the current file is abandoned, its half-written output is removed and the result line reports error.code cancelled (exit code 1).",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_io::{Collected, Interrupts, RunState, run};
    use std::sync::Mutex;

    fn cli(args: &[&str]) -> (i32, Vec<Value>) {
        let out = Collected::new();
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let code = run(&argv, &app(), &out, &Interrupts::new(), &Mutex::new(RunState::default()));
        (code, out.objects())
    }

    fn png(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, image_bytes()).unwrap();
    }

    /// A photo-like PNG.
    fn image_bytes() -> Vec<u8> {
        let px = (0..240u32).flat_map(|y| (0..320u32).flat_map(move |x| [(x * 7 / 9) as u8, ((x + y) / 3) as u8, ((x * y) >> 9) as u8 ^ ((x * 31 + y * 17) as u8 & 7)])).collect();
        let p = mc_image::Picture { w: 320, h: 240, channels: 3, px };
        mc_image::enc::encode(&p, mc_image::Format::Png, mc_image::Quality { q: 100, full_colour: true }, mc_image::enc::Effort::Trial).unwrap()
    }

    #[test]
    fn values_are_read_like_people_write_them() {
        assert_eq!(moment("1:02:03.5"), Some(3723.5));
        assert_eq!((moment("x"), moment("1:2:3:4"), moment("-3")), (None, None, None));
        assert_eq!(part("1:05-2:10").unwrap(), (65.0, Some(130.0)));
        assert_eq!((part("90-").unwrap(), part("-30").unwrap()), ((90.0, None), (0.0, Some(30.0))));
        assert!(part("20-5").is_err() && part("-").is_err() && part("5").is_err());
        assert_eq!(size("--res", "1080P", 240, 7680).unwrap(), "1080p");
        assert_eq!(size("--res", "1600px", 240, 7680).unwrap(), "1600px");
        assert_eq!(size("--image-res", "original", 100, 10_000).unwrap(), "Orijinal");
        assert!(size("--res", "144p", 240, 7680).is_err() && size("--image-res", "50", 100, 10_000).is_err());
    }

    #[test]
    fn wrong_options_end_before_anything_happens() {
        let me = std::env::current_exe().unwrap().display().to_string();
        for args in [
            &["compress", "Z:\\yok.jpg"][..], &["compress", &me, "--level", "max", "--crf", "20"], &["compress", &me, "--target-size", "çok"], &["compress", &me, "--beside", "--out", "x"],
            &["compress", &me, "--image-quality", "0"], &["compress", &me, "--trim", "9"], &["compress"], &["compress", &me, "--profile", "yok"],
        ] {
            let (code, lines) = cli(args);
            assert_eq!((code, lines.len()), (2, 1), "{args:?} {lines:?}");
            assert_eq!(lines[0]["ok"], false);
        }
    }

    #[test]
    fn photos_are_compressed_and_the_second_time_skipped() {
        let dir = std::env::temp_dir().join(format!("mc-cli-{}", std::process::id()));
        let (src, out) = (dir.join("kaynak"), dir.join("çıktı"));
        png(&src.join("foto.png"));
        png(&src.join("alt").join("iki.png"));
        std::fs::write(src.join("not.txt"), "x").unwrap();
        let (s, o) = (src.display().to_string(), out.display().to_string());
        let (code, lines) = cli(&["compress", &s, "--out", &o, "--subfolders", "--profile", "fast"]);
        let last = lines.last().unwrap();
        assert_eq!(code, 0, "{last}");
        assert_eq!((last["totals"]["ok"].as_u64(), last["files"][0]["status"].as_str()), (Some(2), Some("ok")));
        assert!(out.join("alt").join("iki.jpg").is_file() && last["files"][0]["score"].as_f64().unwrap() > 50.0);
        assert!(lines.iter().any(|l| l["stage"] == "file_done" && l["index"].is_u64()) && lines[0]["stage"] == "start");
        let (code, lines) = cli(&["compress", &s, "--out", &o, "--subfolders"]);
        assert_eq!((code, lines.last().unwrap()["files"][0]["reason"].as_str()), (0, Some("output_exists")));
        // into its own folder: a clear error
        let (code, lines) = cli(&["compress", &s, "--out", &s]);
        assert_eq!((code, lines[0]["error"]["code"].as_str()), (2, Some("output_is_input")));
        let (code, lines) = cli(&["estimate", &s]);
        let f = &lines.last().unwrap()["files"][0];
        assert!(code == 0 && f["output_bytes"].as_u64().unwrap() < f["input_bytes"].as_u64().unwrap(), "{f}");
        let (_, lines) = cli(&["probe", &src.join("foto.png").display().to_string()]);
        assert_eq!((lines[0]["format"].as_str(), lines[0]["width"].as_u64()), (Some("PNG"), Some(320)));
        let (code, lines) = cli(&["compress", &src.join("not.txt").display().to_string(), "--out", &o]);
        assert_eq!((code, lines.last().unwrap()["error"]["code"].as_str()), (1, Some("no_files")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_command_describes_itself() {
        let (code, lines) = cli(&["help"]);
        assert_eq!((code, lines[0]["commands"].as_array().unwrap().len() >= 6), (0, true));
        let (_, lines) = cli(&["profiles"]);
        assert_eq!(lines[0]["profiles"].as_array().unwrap().len(), profiles::BUILT_IN.len());
        let raw = |s: &str| requested(&s.split(' ').map(OsString::from).collect::<Vec<_>>());
        assert!(raw("x.exe --cli help") && !raw("x.exe --minimized --cli") && !raw("x.exe"));
    }
}
