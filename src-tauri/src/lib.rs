//! MediaSlim (MediaCompressor): the window, the tray, the notices and the update around the engine (mc-engine). The UI (Svelte,
//! `src/`) talks to the app through the commands below and in commands.rs (contract: `src/lib/api.ts`).
//!
//! Compatible with 1.x: the same settings file, the same autostart value, the same downloaded ffmpeg, the same update
//! probation folder, the same flags (`--minimized`, paths from "Gönder", `--wait-pid`, `--updated`, `--kaldir
//! [--sessiz]`, `--cli …`) and the same AppUserModelID.
mod appstate;
mod cli;
mod commands;
#[cfg(test)]
mod kit_tests;
mod media;
mod shell;
mod shellmenu;
mod system;
mod tray;
mod watch;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

pub use appstate::AppState;

/// tauri.conf.json's identifier (the single instance, the web view's data folder, the autostart value's name).
/// What people call it since 2.1 (before: "Medya Sıkıştırıcı"). Its exe, folders and place on the update server are still
/// MediaCompressor's, so that settings, updates and shortcuts go on.
pub const NAME: &str = "MediaSlim";
pub const IDENTIFIER: &str = "com.mediacompressor.app";

// The parts all the apps share: crates/app-kit, and what needs Tauri in crates/app-shell. The names are used as if they
// were this crate's own.
pub(crate) use app_kit::log::tagged as log_tagged;
pub(crate) use app_kit::{autostart, cli_io, dialogs, lang, remote_notice, tektik, tf, updater};
use app_shell::{start, toast, update, window};
pub(crate) use app_shell::window::{
    hide as hide_window, open_settings, open_update, set_webview_visible, show as show_window, toggle as toggle_window,
    visible as window_visible,
};

app_kit::app! {
    name: "MediaCompressor",
    title: NAME,
    version: env!("CARGO_PKG_VERSION"),
    identifier: IDENTIFIER,
    shortcut_id: "MediaCompressor.App",
    env: "MEDIACOMPRESSOR",
    events: "mc",
    language: || app_kit::lang::setting_in(&mc_core::config::config_dir().join("config.json"), &["language"]),
    removed: shellmenu::leave,
}

/// The window's state (`AppView` in api.ts), whenever it changed.
pub const STATE_EVENT: &str = "mc://state";
/// Everything about updates (`UpdateStatus`), whenever it changed.
pub const UPDATE_EVENT: &str = "mc://update";
/// Something in the queue is new (payload: its clock): the window asks for it with `queue`.
pub const QUEUE_EVENT: &str = "mc://queue";
/// A message for the window's own toast (payload: `toast::Toast`).
pub const NOTIFY_EVENT: &str = "mc://notify";

// ------------------------------------------------------------------ windows

/// One setting from outside the window (the tray's theme list).
pub fn set_setting(app: &AppHandle, key: &str, value: &Value) {
    if let Some(s) = app.try_state::<Arc<AppState>>() {
        let _ = s.set(key, value);
        app_shell::tray::update(app);
    }
}

/// A message for the user: in the window's own toast while the window is open, else the desktop notice (only with
/// "Bildirimler" on, unless `force`). The same message twice in a row shows once.
pub fn notify(app: &AppHandle, kind: &'static str, key: &str, arg: &str, action: &'static str, force: bool) {
    notify_path(app, kind, key, arg, action, "", force);
}

pub(crate) fn notify_path(app: &AppHandle, kind: &'static str, key: &str, arg: &str, action: &'static str, path: &str, force: bool) {
    let Some(state) = app.try_state::<Arc<AppState>>() else { return };
    let Some(mut t) = state.toasts.make(kind, key, arg, action, Instant::now()) else { return };
    t.path = path.into();
    if window_visible(app) {
        let _ = app.emit_to("main", NOTIFY_EVENT, &t);
    } else if force || state.flag("show_notifications") {
        state.toasts.set(Some(t));
        notice_follows(app, &state);
    }
}

/// What the notice window shows now.
pub fn notice_view(app: &AppHandle, state: &AppState) -> Value {
    let visible = window_visible(app);
    let look = state.menu_state(visible);
    json!({"toast": if visible { None } else { state.toasts.current() }, "theme": look.theme, "style": look.style, "lang": look.lang, "accent": look.accent})
}

/// Shows, updates or closes the notice window after a message was set or the main window was shown.
pub fn notice_follows(app: &AppHandle, state: &AppState) {
    let view = notice_view(app, state);
    if view["toast"].is_null() { toast::hide(app) } else { toast::show(app, &view) }
}

/// Explorer handed files over: they wait in the inbox (shellmenu.rs), and the others of the same click follow.
fn hand_over(app: &AppHandle) {
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(shellmenu::GATHER);
        WAITING.store(false, Ordering::SeqCst);
        if let Some(s) = app.try_state::<Arc<AppState>>().map(|s| s.inner().clone()) {
            commands::from_explorer(&app, &s);
        }
    });
}

pub fn quit(app: &AppHandle) {
    let Some(s) = app.try_state::<Arc<AppState>>() else {
        app.exit(0);
        return;
    };
    if s.quitting.swap(true, Ordering::Relaxed) {
        return;
    }
    let (state, h) = (s.inner().clone(), app.clone());
    std::thread::spawn(move || {
        // if something does not end (a stuck web view, a disk that hangs), the process still does
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(8));
            std::process::exit(0);
        });
        commands::end_all(&state);
        h.exit(0);
    });
}

// ------------------------------------------------------------------ background loops

/// Ten times a second: sends the state to the window whenever it changed, says that the queue has news (at most five
/// times a second), and keeps the tray and the taskbar button current.
fn emitter(app: AppHandle, state: Arc<AppState>) {
    let mut last = (u64::MAX, u64::MAX);
    let mut last_update: Option<Value> = None;
    let (mut last_offer, mut last_run) = (None, None);
    let mut last_visible = false;
    let mut last_queue = 0;
    let mut queue_at = Instant::now();
    while !state.quitting.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
        app_shell::tray::tick(&app);
        let v = (state.rev.load(Ordering::Relaxed), state.kick.load(Ordering::Relaxed));
        let visible = window_visible(&app);
        let shown = visible != last_visible || v.1 != last.1;
        if visible != last_visible {
            if visible {
                state.toasts.clear();
            }
            notice_follows(&app, &state);
        }
        if v != last || shown {
            app_shell::tray::update(&app);
            if visible {
                let _ = app.emit_to("main", STATE_EVENT, state.view(autostart::is_enabled()));
            }
            if shown {
                last_update = None; // a window show sends the update status again too
            }
            (last, last_visible) = (v, visible);
        }
        if let Some(e) = state.engine() {
            let now = e.rev();
            if visible && (shown || (now != last_queue && queue_at.elapsed() >= Duration::from_millis(200))) {
                (last_queue, queue_at) = (now, Instant::now());
                let _ = app.emit_to("main", QUEUE_EVENT, now);
            }
            let run = e.is_running().then(|| e.percent());
            if run != last_run {
                last_run = run;
                app_shell::tray::update(&app);
                taskbar(&app, run);
            }
        }
        let offer = state.update.offer().map(|o| o.version);
        if offer != last_offer {
            app_shell::tray::update(&app);
            last_offer = offer;
        }
        let up = serde_json::to_value(update::status(&*state, visible)).ok();
        if up != last_update {
            if let Some(u) = &up {
                let _ = app.emit(UPDATE_EVENT, u);
            }
            last_update = up;
        }
    }
}

/// The bar on the taskbar button.
fn taskbar(app: &AppHandle, percent: Option<u32>) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    if let Some(w) = app.get_webview_window("main") {
        let status = if percent.is_some() { ProgressBarStatus::Normal } else { ProgressBarStatus::None };
        let _ = w.set_progress_bar(ProgressBarState { status: Some(status), progress: Some(u64::from(percent.unwrap_or(0))) });
    }
}

/// Every second: a settings file changed outside the app (the command line, an editor) is taken.
fn watcher(state: Arc<AppState>) {
    while !state.quitting.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        state.reload_external();
    }
}

pub fn run() {
    if let Some(code) = cli::from_env() {
        std::process::exit(code);
    }
    // Unattended install: an exe named "...Katılımsız..." installs itself for this user and starts the installed copy;
    // `--kaldir` removes the installed copy (tektik.rs). Before the update probation and the single instance.
    if let Some(code) = tektik::handle() {
        std::process::exit(code);
    }
    start::begin();
    start::wait_for_previous_instance();
    let args: Vec<String> = std::env::args().collect();
    let minimized = args.iter().any(|a| a == "--minimized");
    let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    let given = shellmenu::given(&args, &cwd);
    // (before the single instance: the copy that runs, or the first of several, takes it from there)
    if let Some(g) = &given {
        shellmenu::put(g);
    }
    let handed = given.is_some();
    // At sign-in (the Run value) the desktop is busy for a moment: 1.x waited 2 s too (not after an update).
    if minimized && updater::updated_from(&args).is_none() {
        std::thread::sleep(Duration::from_secs(2));
    }
    if !cfg!(debug_assertions) && updater::startup_guard(&appstate::identifier()) {
        return;
    }
    start::set_app_id();
    let mut context = tauri::generate_context!();
    let dir = mc_core::config::config_dir();
    // A copy with a folder of its own is another app: the single instance must not hand it to the installed one.
    context.config_mut().identifier = appstate::identifier();
    let _ = std::fs::create_dir_all(&dir);
    app_kit::log::panics_go_to(&dir);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            // a second start from the Run value stays quiet; one with files waits for all of them; any other start
            // shows the window
            if shellmenu::given(&args, &cwd).is_some() {
                hand_over(app);
            } else if !args.iter().any(|a| a == "--minimized") {
                show_window(app);
            }
        }))
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, |ctx, request, reply| {
            match ctx.app_handle().try_state::<Arc<AppState>>() {
                Some(s) if ctx.webview_label() == "main" => media::handle(s.inner().clone(), &request, Box::new(move |r| reply.respond(r))),
                _ => reply.respond(tauri::http::Response::<Vec<u8>>::default()),
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::queue,
            commands::set_settings,
            commands::reset_settings,
            commands::apply_preset,
            commands::save_preset,
            commands::delete_preset,
            commands::set_autostart,
            commands::set_shell_menu,
            commands::add_paths,
            commands::pick,
            commands::paste_files,
            commands::paste_image,
            commands::remove,
            commands::clear,
            commands::set_overrides,
            commands::again,
            commands::front,
            commands::start,
            commands::pause,
            commands::stop,
            commands::stop_item,
            commands::set_after,
            commands::cancel_shutdown,
            commands::open_item,
            commands::show_item,
            commands::open_output,
            commands::open_data_folder,
            commands::open_folder,
            commands::open_link,
            commands::pick_folder,
            commands::copy_results,
            commands::drag_results,
            commands::copy_text,
            commands::compare_image,
            commands::compare_size,
            commands::compare_film,
            commands::compare_end,
            commands::ffmpeg_download,
            commands::ffmpeg_cancel,
            commands::can_replace,
            commands::notice_state,
            commands::notice_size,
            commands::notice_hide,
            commands::notice_action,
            window::window_minimize,
            window::window_toggle_maximize,
            window::window_hide,
            window::window_start_drag,
            window::quit_app,
            update::get_update,
            update::check_update_now,
            update::start_update,
            update::install_update_now,
            update::cancel_update,
            update::decline_update,
            app_shell::tray::tray_menu_state,
            app_shell::tray::tray_menu_action,
            app_shell::tray::tray_menu_size,
            app_shell::tray::tray_menu_hide
        ])
        .setup(move |app| {
            let update = update::Updates::restore(&dir, &dir);
            let updated = !update.updated_from.is_empty();
            let state = Arc::new(AppState::load(update));
            app_shell::manage(app.handle(), &state);
            // the windows are created only now (`"create": false`): their first commands find the state managed
            for cfg in app.config().app.windows.clone() {
                match cfg.label.as_str() {
                    // the tray's menu (hidden until a right click); without it the tray falls back to the native menu
                    app_shell::tray::MENU_LABEL => app_shell::tray::make_menu_from(app.handle(), &cfg),
                    // the desktop notice is made only when there is something to say
                    toast::TOAST_LABEL => {}
                    _ => {
                        tauri::WebviewWindowBuilder::from_config(app.handle(), &cfg)?.build()?;
                    }
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                window::stays_in_tray(&w);
            }
            let (h, st) = (app.handle().clone(), state.clone());
            let temp = mc_core::config::data_dir().join("temp");
            let _ = std::fs::remove_dir_all(&temp); // pieces of a run that was cut off
            mc_engine::set_calm(state.flag("calm"));
            let engine = mc_engine::Engine::new(temp, state.settings(), state.flag("estimate"), Box::new(move |sum| commands::ended(&h, &st, sum)));
            let _ = state.engine.set(engine);
            let st = state.clone();
            std::thread::Builder::new().name("MediaCompressor-ffmpeg".into()).spawn(move || commands::find_ffmpeg(&st))?;
            let (h, st) = (app.handle().clone(), state.clone());
            std::thread::Builder::new().name("MediaCompressor-watch".into()).spawn(move || watch::run(h, st))?;
            std::thread::spawn(shellmenu::refresh);
            std::thread::spawn(commands::tidy_pasted);
            app_shell::tray::create(app.handle())?;

            // "Açılışta Başlat" stays off until the user turns it on (1.x's default; the welcome dialog offers it).
            // A Run value that points at another exe (moved, or installed by Katılımsız) follows this one (a development
            // build never touches it).
            if !cfg!(debug_assertions) {
                autostart::repair();
            }

            // Hidden only with `--minimized` (1.x's rule); a first run or `--show-window` always shows the window.
            // Files from Explorer open it themselves, if they are for the list.
            if state.first_run || (!minimized && !handed) || args.iter().any(|a| a == "--show-window") {
                show_window(app.handle());
            } else if let Some(w) = app.get_webview_window("main") {
                set_webview_visible(&w, false);
            }
            if updated {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(2500));
                    notify(&h, "success", "updated_to", env!("CARGO_PKG_VERSION"), "", false);
                });
            }
            // Explorer starts several copies at once: letters of those that found no window yet lie in the inbox
            let h = app.handle().clone();
            std::thread::spawn(move || {
                for _ in 0..20 {
                    hand_over(&h);
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
            let (h, st) = (app.handle().clone(), state.clone());
            std::thread::Builder::new().name("MediaCompressor-emitter".into()).spawn(move || emitter(h, st))?;
            let st = state.clone();
            std::thread::Builder::new().name("MediaCompressor-settings".into()).spawn(move || watcher(st))?;

            std::thread::spawn(updater::remove_stale_download);
            start::confirm_after_a_minute();
            update::spawn_loop(app.handle());
            Ok(())
        })
        .build(context)
        .expect("MediaCompressor could not start");
    app.run(|h, e| match e {
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            // closing the last window must not end the app (it lives in the tray); `exit(0)` from quit() does
            if code.is_none() {
                api.prevent_exit();
            } else if let Some(s) = h.try_state::<Arc<AppState>>() {
                s.quitting.store(true, Ordering::Relaxed);
            }
        }
        tauri::RunEvent::Exit => {
            start::confirm_on_exit();
        }
        _ => {}
    });
}

