//! What the window asks for (contract: `src/lib/api.ts`). Errors are keys of the UI's dictionary, never sentences.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use mc_core::config;
use mc_core::job::{AfterJob, Make, OutputMode, Overrides, Settings};
use mc_core::kinds::Kind;
use mc_core::names::Where;
use mc_engine::{Changes, Plan, Status, Summary, Trouble};
use mc_video::Control;
use serde_json::{Map, Value, json};
use tauri::{AppHandle, State, WebviewWindow};

use crate::appstate::{AppState, Ffmpeg, checked_all, lock};
use crate::media::Side;
use crate::{autostart, dialogs, notify, notify_path, system};

type S<'a> = State<'a, Arc<AppState>>;
type Answer<T = ()> = Result<T, String>;

const NOT_READY: &str = "not_ready";
/// Seconds of a film that are shown before and after.
const PIECE: f64 = 4.0;

/// Runs something slow away from the threads that answer the window.
async fn away<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "unexpected".into())
}

fn said(t: Trouble) -> String {
    if t.detail.is_empty() { t.key.into() } else { format!("{}|{}", t.key, t.detail) }
}

// ------------------------------------------------------------------ state and settings

#[tauri::command(async)]
pub fn get_state(state: S) -> Value {
    state.view(crate::autostart_on())
}

/// What is new in the queue since `since` (0 = everything).
#[tauri::command(async)]
pub fn queue(state: S, since: u64) -> Answer<Changes> {
    Ok(state.engine().ok_or(NOT_READY)?.changes(since))
}

#[tauri::command(async)]
pub fn set_settings(app: AppHandle, state: S, values: Map<String, Value>) -> Answer {
    let before = state.text("language");
    state.set_all(&values)?;
    if state.text("language") != before {
        std::thread::spawn(crate::shellmenu::refresh);
    }
    crate::tray::update(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn reset_settings(app: AppHandle, state: S) -> Answer {
    state.reset()?;
    crate::tray::update(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn apply_preset(state: S, id: String) -> Answer {
    state.apply_preset(&id)
}

#[tauri::command(async)]
pub fn save_preset(state: S, name: String) -> Answer<String> {
    state.save_preset(&name)
}

#[tauri::command(async)]
pub fn delete_preset(state: S, id: String) -> Answer {
    state.delete_preset(&id)
}

#[tauri::command(async)]
pub fn set_autostart(state: S, enabled: bool) -> Answer<bool> {
    let on = autostart::RegistryAutostart { identifier: crate::IDENTIFIER.into() }.set_enabled(enabled, true)?;
    state.set_raw("start_with_windows", on.into());
    state.bump();
    Ok(on)
}

/// "Medya Sıkıştırıcı" on Explorer's right click and in its Send To menu.
#[tauri::command(async)]
pub fn set_shell_menu(state: S, enabled: bool) -> Answer<bool> {
    let on = crate::shellmenu::set(enabled)?;
    state.set_raw("send_to", on.into());
    state.bump();
    Ok(on)
}

// ------------------------------------------------------------------ the queue

#[tauri::command]
pub async fn add_paths(state: S<'_>, paths: Vec<PathBuf>) -> Answer<usize> {
    let s = state.inner().clone();
    away(move || s.add(&paths)).await
}

/// The Open dialog: files (several) or folders.
#[tauri::command]
pub async fn pick(window: WebviewWindow, state: S<'_>, folder: bool) -> Answer<usize> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let s = state.inner().clone();
    away(move || {
        let t = crate::lang::t;
        let title = if folder { t("Klasörleri Seçin", "Choose Folders") } else { t("Fotoğraf, Video ya da Ses Seçin", "Choose Photos, Videos or Sounds") };
        let all = |lists: &[&[&str]]| lists.iter().flat_map(|l| l.iter()).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
        use mc_core::kinds::{AUDIO_EXTS as A, IMAGE_EXTS as I, VIDEO_EXTS as V};
        let (every, images, videos, sounds) = (all(&[I, V, A]), all(&[I]), all(&[V]), all(&[A]));
        let filters = [(t("Tüm Medya", "All Media"), every.as_str()), (t("Fotoğraflar", "Photos"), &images), (t("Videolar", "Videos"), &videos), (t("Sesler", "Sounds"), &sounds)];
        let paths = dialogs::open_many(title, &filters, owner, folder);
        if paths.is_empty() { 0 } else { s.add(&paths) }
    })
    .await
}

/// Ctrl+V: files copied in Explorer; none = the page looks for a picture itself (`paste_image`).
#[tauri::command]
pub async fn paste_files(state: S<'_>) -> Answer<Option<usize>> {
    let s = state.inner().clone();
    away(move || {
        let files: Vec<PathBuf> = system::copied_files().into_iter().filter(|p| p.exists()).collect();
        (!files.is_empty()).then(|| s.add(&files))
    })
    .await
}

const PICTURE_MAX: usize = 200 * 1024 * 1024;

fn pasted_dir() -> PathBuf {
    config::data_dir().join("pasted")
}

/// A picture from the clipboard (a screenshot) becomes a file and joins the list.
#[tauri::command(async)]
pub fn paste_image(state: S, request: tauri::ipc::Request) -> Answer<usize> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else { return Err("paste_failed".into()) };
    let file = save_picture(&pasted_dir(), crate::lang::t("Görsel", "Picture"), png).ok_or("paste_failed")?;
    Ok(state.add(&[file]))
}

fn save_picture(dir: &Path, word: &str, png: &[u8]) -> Option<PathBuf> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || png.len() > PICTURE_MAX {
        return None;
    }
    std::fs::create_dir_all(dir).ok()?;
    let file = mc_core::names::free_name(&dir.join(format!("{word} {}.png", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"))));
    std::fs::write(&file, png).ok()?;
    Some(file)
}

/// Pasted pictures are kept for a week.
pub fn tidy_pasted() {
    let old = |p: &Path| p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 7 * 86_400);
    for file in std::fs::read_dir(pasted_dir()).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| old(f)) {
        let _ = std::fs::remove_file(file);
    }
}

#[tauri::command(async)]
pub fn remove(state: S, ids: Vec<u64>) -> Answer {
    state.engine().ok_or(NOT_READY)?.remove(&ids);
    Ok(())
}

#[tauri::command(async)]
pub fn clear(state: S, finished: bool) -> Answer {
    state.engine().ok_or(NOT_READY)?.clear(finished);
    Ok(())
}

/// Exceptions of single files; a key with "unset" goes back to the general setting.
#[tauri::command(async)]
pub fn set_overrides(state: S, ids: Vec<u64>, change: Map<String, Value>) -> Answer {
    let engine = state.engine().ok_or(NOT_READY)?;
    // checked as a whole before anything changes
    patched(&Overrides::default(), &change).ok_or("invalid_value")?;
    engine.set_overrides(&ids, |o| {
        if let Some(n) = patched(o, &change) {
            *o = n;
        }
    });
    Ok(())
}

fn patched(o: &Overrides, change: &Map<String, Value>) -> Option<Overrides> {
    let mut m = serde_json::to_value(o).ok()?.as_object()?.clone();
    for (k, v) in change {
        if v.as_str() == Some("unset") { m.remove(k) } else { m.insert(k.clone(), v.clone()) };
    }
    let ok = |v: Option<Option<u32>>| v.flatten().is_none_or(|e| (16..=20_000).contains(&e));
    serde_json::from_value::<Overrides>(m.into()).ok().filter(|o| {
        ok(o.video_edge) && ok(o.image_edge) && o.fps.flatten().is_none_or(|f| (1.0..=240.0).contains(&f)) && o.trim.is_none_or(|t| t.start >= 0.0 && t.end >= t.start && t.total > 0.0)
    })
}

#[tauri::command(async)]
pub fn again(state: S, ids: Vec<u64>) -> Answer {
    state.engine().ok_or(NOT_READY)?.again(&ids);
    Ok(())
}

/// The files on screen, so that they are looked at first.
#[tauri::command(async)]
pub fn front(state: S, ids: Vec<u64>) {
    if let Some(e) = state.engine() {
        e.front(ids);
    }
}

// ------------------------------------------------------------------ the run

/// Starts a run; what every start has in common.
pub fn begin(app: &AppHandle, state: &Arc<AppState>, plan: Plan) -> usize {
    let Some(e) = state.engine() else { return 0 };
    let n = e.start(plan);
    if n == 0 {
        return 0;
    }
    *lock(&state.awake) = Some(mc_engine::power::Awake::new());
    crate::tray::update(app);
    n
}

/// "Başlat". Films without ffmpeg are refused as a whole, so that nobody waits for a list of errors.
#[tauri::command(async)]
pub fn start(app: AppHandle, state: S, only: Option<Vec<u64>>, without_films: bool) -> Answer<usize> {
    let e = state.engine().ok_or(NOT_READY)?;
    let mut only = only;
    if !matches!(*lock(&state.ffmpeg), Ffmpeg::Found(_)) {
        let (films, others): (Vec<_>, Vec<_>) = e.changes(0).items.into_iter()
            .filter(|i| i.status == Status::Waiting && only.as_ref().is_none_or(|o| o.contains(&i.id)))
            .partition(|i| i.kind != Kind::Image);
        if !films.is_empty() {
            if !without_films {
                return Err("needs_ffmpeg".into());
            }
            only = Some(others.iter().map(|i| i.id).collect());
        }
    }
    Ok(begin(&app, state.inner(), state.plan(only)))
}

#[tauri::command(async)]
pub fn pause(app: AppHandle, state: S, on: bool) -> Answer {
    state.engine().ok_or(NOT_READY)?.pause(on);
    // while it stands still the computer may sleep
    *lock(&state.awake) = (!on).then(mc_engine::power::Awake::new);
    crate::tray::update(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn stop(state: S) -> Answer {
    lock(&state.later).clear();
    state.engine().ok_or(NOT_READY)?.stop();
    Ok(())
}

#[tauri::command(async)]
pub fn stop_item(state: S, id: u64) -> Answer {
    state.engine().ok_or(NOT_READY)?.stop_item(id);
    Ok(())
}

/// "Bitince": nothing, sleep or shut down; for this session only.
#[tauri::command(async)]
pub fn set_after(state: S, what: String) -> Answer {
    *lock(&state.after) = AfterJob::parse(&what).ok_or("invalid_value")?;
    state.bump();
    Ok(())
}

#[tauri::command(async)]
pub fn cancel_shutdown() -> bool {
    mc_engine::power::cancel_shut_down()
}

/// A run is over (from the engine's thread).
pub fn ended(app: &AppHandle, state: &Arc<AppState>, s: Summary) {
    state.remember(&s);
    crate::tray::update(app);
    // what Explorer asked for in the meantime
    if !s.ended && next_from_explorer(app, state) {
        return;
    }
    *lock(&state.awake) = None;
    if s.ended {
        return;
    }
    let saved = s.before.saturating_sub(s.after);
    let folder = s.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default();
    let arg = format!("{}\u{1}{saved}\u{1}{}\u{1}{}", s.done + s.kept, s.failed, s.before);
    let (kind, key) = match (s.done + s.kept, s.failed) {
        (0, 0) => ("info", "run_skipped"),
        (0, _) => ("error", "run_failed"),
        (_, 0) => ("success", "run_done"),
        _ => ("warn", "run_partly"),
    };
    notify_path(app, kind, key, &arg, if folder.is_empty() { "show" } else { "folder" }, &folder, false);
    if state.flag("open_output_when_done") && s.done > 0 && !folder.is_empty() {
        let _ = system::open(Path::new(&folder));
    }
    let after = std::mem::take(&mut *lock(&state.after));
    state.bump();
    match after {
        AfterJob::Nothing => {}
        AfterJob::Sleep => {
            mc_engine::power::sleep_now();
        }
        AfterJob::ShutDown => {
            mc_engine::power::shut_down_soon();
            crate::show_window(app);
            notify(app, "warn", "shutting_down", "", "", true);
        }
    }
}

// ------------------------------------------------------------------ Explorer

/// Takes what Explorer left in the inbox: into the list, or straight into a run. True when there was something.
pub fn from_explorer(app: &AppHandle, state: &Arc<AppState>) -> bool {
    let given = crate::shellmenu::take();
    let mut shown = false;
    for g in &given {
        if !g.now {
            state.add(&g.paths);
            shown = true;
            continue;
        }
        let Some(e) = state.engine() else { continue };
        let ids = e.add(&g.paths, mc_core::kinds::Filter::All, true, None);
        if ids.is_empty() {
            continue;
        }
        lock(&state.later).push_back((ids, g.preset.clone()));
        if !e.is_running() {
            next_from_explorer(app, state);
        }
    }
    if shown {
        crate::show_window(app);
    }
    !given.is_empty()
}

/// The next click of Explorer: its files are written next to the originals, without opening the window.
fn next_from_explorer(app: &AppHandle, state: &Arc<AppState>) -> bool {
    let Some((ids, preset)) = lock(&state.later).pop_front() else { return false };
    let s = state.settings_with(&preset);
    let plan = Plan { place: Where::Beside { suffix: state.suffix() }, suffix: state.suffix(), on_exists: mc_core::job::OnExists::Rename, keep_dates: s.keep_dates, only: Some(ids), settings: Some(s) };
    let n = begin(app, state, plan);
    if n > 0 {
        notify(app, "info", "explorer_started", &n.to_string(), "show", false);
    }
    n > 0
}

// ------------------------------------------------------------------ files on this computer

/// Opens a file with its program or a folder in Explorer; `result` = what was made from it.
#[tauri::command(async)]
pub fn open_item(state: S, id: u64, result: bool) -> Answer {
    let path = path_of(&state, id, result)?;
    system::open(&path).map_err(|_| "open_failed".into())
}

fn path_of(state: &AppState, id: u64, result: bool) -> Answer<PathBuf> {
    let i = state.engine().and_then(|e| e.item(id)).ok_or("item_gone")?;
    let p = if result { i.outcome.map(|o| o.path).ok_or("item_gone")? } else { i.path };
    if p.exists() { Ok(p) } else { Err("file_gone".into()) }
}

#[tauri::command(async)]
pub fn show_item(state: S, id: u64, result: bool) -> Answer {
    system::select(&path_of(&state, id, result)?);
    Ok(())
}

pub fn open_output_of(state: &AppState) {
    let folder = state.output_dir();
    let _ = std::fs::create_dir_all(&folder);
    let _ = system::open(&folder);
}

#[tauri::command(async)]
pub fn open_output(state: S) {
    // after a run the results may lie elsewhere (next to the originals)
    let last = state.engine().and_then(|e| e.changes(u64::MAX).last).and_then(|s| s.folder).filter(|f| f.is_dir());
    match last {
        Some(f) => drop(system::open(&f)),
        None => open_output_of(&state),
    }
}

#[tauri::command(async)]
pub fn open_data_folder(state: S) {
    let _ = system::open(&state.dir);
}

#[tauri::command(async)]
pub fn open_link(url: String) -> bool {
    crate::updater::validate_url(&url) && system::open(Path::new(&url)).is_ok()
}

#[tauri::command]
pub async fn pick_folder(window: WebviewWindow, state: S<'_>, purpose: String) -> Answer<Option<String>> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let s = state.inner().clone();
    let (key, title) = match purpose.as_str() {
        "watch" => ("watch_folder", crate::lang::t("İzlenecek Klasörü Seçin", "Choose the Folder to Watch")),
        _ => ("last_output", crate::lang::t("Çıktı Klasörünü Seçin", "Choose the Output Folder")),
    };
    let picked = away(move || dialogs::open(title, &[], owner, true)).await?.map(|p| p.display().to_string());
    if let Some(p) = &picked {
        s.set(key, &json!(p))?;
    }
    Ok(picked)
}

fn results(state: &AppState, ids: &[u64]) -> Vec<PathBuf> {
    let Some(e) = state.engine() else { return vec![] };
    ids.iter().filter_map(|id| Some(e.item(*id)?.outcome?.path)).filter(|p| p.is_file()).collect()
}

/// The finished files on the clipboard, to be pasted into a chat.
#[tauri::command(async)]
pub fn copy_results(state: S, ids: Vec<u64>) -> Answer<usize> {
    let files = results(&state, &ids);
    if files.is_empty() {
        return Err("item_gone".into());
    }
    system::copy_files(&files).map_err(|_| "copy_failed")?;
    Ok(files.len())
}

/// Drags finished files out of the window (called while the button is down).
#[tauri::command]
pub fn drag_results(app: AppHandle, window: WebviewWindow, state: S, ids: Vec<u64>) {
    let files = results(&state, &ids);
    if files.is_empty() {
        return;
    }
    let _ = app.run_on_main_thread(move || {
        if let Ok(h) = window.hwnd() {
            system::drag_files(windows::Win32::Foundation::HWND(h.0), &files);
        }
    });
}

#[tauri::command(async)]
pub fn copy_text(text: String) -> Answer {
    system::copy_text(&text).map_err(|_| "copy_failed".into())
}

// ------------------------------------------------------------------ before and after

/// The list's settings with the changes the comparison tries out.
fn tried(state: &AppState, change: &Map<String, Value>) -> Answer<Settings> {
    let change = checked_all(change)?;
    Ok(state.with_config(|c| {
        let mut all = c.values().clone();
        all.extend(change);
        Settings::from_map(&all)
    }))
}

/// A photo as it would be written with these settings: the addresses of both sides and what it costs.
#[tauri::command]
pub async fn compare_image(state: S<'_>, id: u64, change: Map<String, Value>) -> Answer<Value> {
    let (s, settings) = (state.inner().clone(), tried(&state, &change)?);
    let job = s.media.new_job();
    away(move || image_sides(&s, id, &settings, &job)).await?
}

fn image_sides(s: &AppState, id: u64, settings: &Settings, job: &Control) -> Answer<Value> {
    let e = s.engine().ok_or(NOT_READY)?;
    let path = e.item(id).ok_or("item_gone")?.path;
    let d = e.try_image(id, settings, job).map_err(said)?;
    let file = std::fs::read(&path).map_err(|_| "file_gone")?;
    let shown = |bytes: &[u8]| -> Answer<Side> {
        Ok(match mc_image::show::plain_mime(bytes) {
            Some(mime) => Side::Bytes(Arc::new(bytes.to_vec()), mime),
            None => mc_image::show::shown(bytes).map(|(b, mime)| Side::Bytes(Arc::new(b), mime)).map_err(|_| "damaged")?,
        })
    };
    let before = match mc_image::show::plain_mime(&file) {
        Some(mime) => Side::File(path, mime),
        None => shown(&file)?,
    };
    let full = mc_image::dimensions(&file).unwrap_or(d.size);
    Ok(json!({
        "before": s.media.offer(before),
        "after": s.media.offer(shown(&d.bytes)?),
        "beforeBytes": file.len(), "afterBytes": d.bytes.len(),
        "beforeSize": full, "afterSize": d.size,
        "ext": d.ext, "score": d.score, "quality": d.quality.map(|q| q.q),
        "kept": d.bytes == file,
    }))
}

/// How big a photo would be in another format or with another quality.
#[tauri::command]
pub async fn compare_size(state: S<'_>, id: u64, change: Map<String, Value>) -> Answer<Value> {
    let (s, settings) = (state.inner().clone(), tried(&state, &change)?);
    // it belongs to the comparison that is open: a new one ends this too
    let job = lock(&s.media.job).clone();
    away(move || {
        let g = s.engine().ok_or(NOT_READY)?.try_image_size(id, &settings, &job).map_err(said)?;
        Ok(json!({"bytes": g.bytes, "ext": g.ext, "score": g.score}))
    })
    .await?
}

/// A piece of a film before and after; `at` = the second it begins (none = where there is something to see).
#[tauri::command]
pub async fn compare_film(state: S<'_>, id: u64, change: Map<String, Value>, at: Option<f64>) -> Answer<Value> {
    let (s, settings) = (state.inner().clone(), tried(&state, &change)?);
    let job = s.media.new_job();
    away(move || {
        let e = s.engine().ok_or(NOT_READY)?;
        let i = e.item(id).ok_or("item_gone")?;
        let p = e.try_film(id, &settings, at, PIECE, &s.media.film_dir(), &job).map_err(said)?;
        Ok(json!({
            "before": s.media.offer(Side::File(p.before, "video/mp4")),
            "after": s.media.offer(Side::File(p.after, "video/mp4")),
            "beforeBytes": i.bytes, "afterBytes": p.bytes,
            "start": p.start, "seconds": p.seconds, "score": (p.hint.score > 0.0).then_some(p.hint.score), "encoder": p.hint.encoder,
        }))
    })
    .await?
}

#[tauri::command]
pub fn compare_end(state: S) {
    state.media.close();
}

// ------------------------------------------------------------------ ffmpeg

/// Looks for ffmpeg and asks the graphics card what it can do (seconds; on a thread of its own).
pub fn find_ffmpeg(state: &Arc<AppState>) {
    let exe = std::env::current_exe().ok();
    let found = mc_video::ffmpeg::find(&config::data_dir(), &config::legacy_data_dir(), exe.as_deref().and_then(Path::parent));
    set_ffmpeg(state, found);
}

fn set_ffmpeg(state: &Arc<AppState>, t: Option<mc_video::Tools>) {
    let Some(e) = state.engine() else { return };
    *lock(&state.ffmpeg) = t.as_ref().map_or(Ffmpeg::Missing, |t| Ffmpeg::Found(t.ffmpeg.clone()));
    let there = t.is_some();
    e.set_tools(t);
    state.bump();
    let works = if there { e.families() } else { vec![] };
    let cards = e.cards().iter().map(|c| (c.name.clone(), c.family())).collect();
    *lock(&state.hardware) = Some(crate::appstate::Hardware { works, auto: e.family("auto"), cards });
    state.bump();
}

#[tauri::command(async)]
pub fn ffmpeg_download(app: AppHandle, state: S, then_start: bool) -> Answer {
    let s = state.inner().clone();
    let job = Control::new();
    {
        let mut now = lock(&s.ffmpeg);
        if matches!(*now, Ffmpeg::Loading(_)) {
            return Ok(());
        }
        *now = Ffmpeg::Loading(0.0);
        *lock(&s.ffmpeg_job) = Some(job.clone());
    }
    s.bump();
    std::thread::spawn(move || {
        let said = std::cell::Cell::new(0);
        let r = mc_video::ffmpeg::download(&config::data_dir(), &job, &mut |d| {
            let per_mille = (d * 1000.0) as u32;
            if per_mille != said.replace(per_mille) {
                *lock(&s.ffmpeg) = Ffmpeg::Loading(d);
                s.bump();
            }
        });
        *lock(&s.ffmpeg_job) = None;
        match r {
            Ok(t) => {
                set_ffmpeg(&s, Some(t));
                if then_start && !s.engine().is_some_and(|e| e.is_running()) {
                    begin(&app, &s, s.plan(None));
                } else {
                    notify(&app, "success", "ffmpeg_ready", "", "", false);
                }
            }
            Err(e) => {
                use mc_video::ffmpeg::Trouble as T;
                *lock(&s.ffmpeg) = match e {
                    T::Stopped => Ffmpeg::Missing,
                    T::Network(_) => Ffmpeg::Failed("ffmpeg_network"),
                    T::Damaged(_) => Ffmpeg::Failed("ffmpeg_damaged"),
                    T::Disk(_) => Ffmpeg::Failed("ffmpeg_disk"),
                };
                if e != T::Stopped {
                    crate::log_tagged(&s.dir, "ffmpeg", &format!("download failed: {e}"));
                }
            }
        }
        s.bump();
    });
    Ok(())
}

#[tauri::command(async)]
pub fn ffmpeg_cancel(state: S) {
    if let Some(c) = &*lock(&state.ffmpeg_job) {
        c.stop();
    }
}

// ------------------------------------------------------------------ the desktop notice (toast.rs)

#[tauri::command]
pub fn notice_state(app: AppHandle, state: S) -> Value {
    crate::notice_view(&app, &state)
}

#[tauri::command]
pub fn notice_size(app: AppHandle, window: WebviewWindow, height: u32) {
    if window.label() == crate::toast::TOAST_LABEL {
        crate::toast::set_height(&app, height);
    }
}

#[tauri::command]
pub fn notice_hide(app: AppHandle, state: S, window: WebviewWindow) {
    if window.label() == crate::toast::TOAST_LABEL {
        state.toasts.clear();
        crate::notice_follows(&app, &state);
    }
}

/// The notice's button: "update" opens the update, "folder" the results, "show" the window.
#[tauri::command]
pub fn notice_action(app: AppHandle, state: S, window: WebviewWindow, action: String) {
    if window.label() != crate::toast::TOAST_LABEL {
        return;
    }
    let path = state.toasts.current().map(|t| t.path).unwrap_or_default();
    state.toasts.clear();
    crate::notice_follows(&app, &state);
    match action.as_str() {
        "update" => crate::open_update(&app),
        "folder" => open_folder(path),
        _ => crate::show_window(&app),
    }
}

/// The button of a message in the window itself.
#[tauri::command(async)]
pub fn open_folder(path: String) {
    let p = PathBuf::from(path);
    if p.is_absolute() && p.is_dir() {
        std::thread::spawn(move || system::open(&p));
    }
}

/// Where the user keeps the results matters to one more thing: "replace" needs a Recycle Bin.
#[tauri::command(async)]
pub fn can_replace(state: S) -> bool {
    let Some(e) = state.engine() else { return true };
    state.settings().output != OutputMode::Replace || e.changes(0).items.iter().filter(|i| i.status == Status::Waiting && i.make != Make::Gif).all(|i| mc_engine::files::has_recycle_bin(&i.path))
}

/// Everything that still runs is ended (the app closes).
pub fn end_all(state: &AppState) {
    if let Some(c) = &*lock(&state.ffmpeg_job) {
        c.stop();
    }
    crate::media::end(&state.media);
    if let Some(e) = state.engine() {
        e.shut_down();
        for _ in 0..40 {
            if !e.is_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    state.quitting.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn exceptions_are_changed_one_by_one() {
        let o = patched(&Overrides::default(), &m(json!({"videoEdge": null, "level": "max"}))).unwrap();
        assert_eq!(o.video_edge, Some(None));
        let o = patched(&o, &m(json!({"level": "unset", "trim": {"start": 1.0, "end": 2.0, "total": 5.0}}))).unwrap();
        assert!(o.level.is_none() && o.video_edge == Some(None) && o.trim.unwrap().end == 2.0);
        for bad in [json!({"videoEdge": 3}), json!({"level": "best"}), json!({"fps": 0}), json!({"trim": {"start": 3.0, "end": 2.0, "total": 5.0}})] {
            assert_eq!(patched(&Overrides::default(), &m(bad.clone())), None, "{bad}");
        }
    }

    #[test]
    fn a_pasted_picture_becomes_a_file_of_its_own() {
        let dir = std::env::temp_dir().join(format!("mc_paste_{}", std::process::id()));
        let png = b"\x89PNG\r\n\x1a\nrest";
        let first = save_picture(&dir, "Görsel", png).unwrap();
        let second = save_picture(&dir, "Görsel", png).unwrap();
        assert!(first != second && first.file_name().unwrap().to_string_lossy().starts_with("Görsel 20"));
        assert!(save_picture(&dir, "Görsel", b"GIF89a").is_none() && save_picture(&dir, "Görsel", b"").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
