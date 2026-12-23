//! "İzlenen Klasör": every new photo or video in a folder is compressed by itself. The folder is looked at every few
//! seconds (it may lie on a stick or in a network, where Windows says nothing about changes); a file is taken when it has
//! not changed between two looks, so that a copy or a recording that still runs is left alone. What was there when the
//! watch began stays as it is.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use mc_core::kinds::Filter;
use mc_core::names::{self, Where};
use mc_engine::Plan;
use serde_json::{Value, json};
use tauri::AppHandle;

use crate::appstate::{AppState, lock, output_word};

const EVERY: Duration = Duration::from_secs(3);

type Mark = (u64, Option<SystemTime>);

#[derive(Default)]
pub struct Watch {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    folder: PathBuf,
    /// Size and time of every file at the last look; "done" ones are not taken again until they change.
    seen: HashMap<PathBuf, (Mark, bool)>,
    /// Compressed since the watch began.
    taken: usize,
    missing: bool,
}

impl Inner {
    /// One look at the folder: the files that are ready to be taken.
    fn look(&mut self, folder: &Path, files: Vec<(PathBuf, Mark)>) -> Vec<PathBuf> {
        if self.folder != folder {
            // a new watch: everything that is there already is old
            *self = Inner { folder: folder.into(), seen: files.into_iter().map(|(p, m)| (p, (m, true))).collect(), ..Inner::default() };
            return vec![];
        }
        let mut ready = vec![];
        let mut now = HashMap::with_capacity(files.len());
        for (p, m) in files {
            let done = match self.seen.get(&p) {
                Some((old, true)) if *old == m => true,
                Some((old, false)) if *old == m && m.0 > 0 => {
                    ready.push(p.clone());
                    true
                }
                _ => false,
            };
            now.insert(p, (m, done));
        }
        self.seen = now;
        self.taken += ready.len();
        ready
    }
}

impl Watch {
    pub fn view(&self) -> Value {
        let i = lock(&self.inner);
        json!({"taken": i.taken, "missing": i.missing})
    }
}

fn files(folder: &Path, filter: Filter, deep: bool, out: &Path) -> Vec<(PathBuf, Mark)> {
    names::collect(&[folder.to_path_buf()], Some(out), filter, deep)
        .into_iter()
        .filter_map(|p| {
            let m = p.metadata().ok()?;
            Some((p, (m.len(), m.modified().ok())))
        })
        .collect()
}

/// Where the results of a watched folder go: never back into it, or they would be taken again.
fn place(state: &AppState, folder: &Path) -> Where {
    let out = state.output_dir();
    let dir = if state.settings().output == mc_core::job::OutputMode::Folder && names::key(&out) != names::key(folder) { out } else { folder.join(output_word()) };
    Where::Folder { dir, root: Some(folder.into()) }
}

pub fn run(app: AppHandle, state: Arc<AppState>) {
    // files that came while a run was on
    let mut waiting: Vec<PathBuf> = vec![];
    while !state.quitting.load(Ordering::Relaxed) {
        std::thread::sleep(EVERY);
        let (on, folder) = state.with_config(|c| (c.flag("watch_on"), PathBuf::from(c.text("watch_folder"))));
        if !on || folder.as_os_str().is_empty() {
            *lock(&state.watch.inner) = Inner::default();
            waiting.clear();
            continue;
        }
        let missing = !folder.is_dir();
        if missing != std::mem::replace(&mut lock(&state.watch.inner).missing, missing) {
            state.bump();
        }
        if missing {
            continue;
        }
        let Where::Folder { dir, root } = place(&state, &folder) else { continue };
        let (filter, deep) = state.with_config(|c| (Filter::parse(&c.text("file_type")), c.flag("scan_subfolders")));
        let now = files(&folder, filter, deep, &dir);
        waiting.extend(lock(&state.watch.inner).look(&folder, now));
        let Some(engine) = state.engine().filter(|e| !waiting.is_empty() && !e.is_running()) else { continue };
        let ids = engine.add(&std::mem::take(&mut waiting), filter, false, None);
        if ids.is_empty() {
            continue;
        }
        let s = state.settings();
        let plan = Plan { place: Where::Folder { dir, root }, suffix: state.suffix(), on_exists: mc_core::job::OnExists::Rename, keep_dates: s.keep_dates, only: Some(ids), settings: None };
        // the numbers of the run are the settings of this moment
        crate::commands::begin(&app, &state, plan);
        state.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_new_files_are_taken_and_only_once() {
        let mut w = Inner::default();
        let d = Path::new("C:/izle");
        let f = |n: &str, size: u64| (PathBuf::from(format!("C:/izle/{n}")), (size, None));
        assert!(w.look(d, vec![f("eski.jpg", 5)]).is_empty(), "what was there stays");
        assert!(w.look(d, vec![f("eski.jpg", 5), f("yeni.mp4", 10)]).is_empty(), "it may still grow");
        assert!(w.look(d, vec![f("eski.jpg", 5), f("yeni.mp4", 90)]).is_empty(), "it grew");
        assert_eq!(w.look(d, vec![f("eski.jpg", 5), f("yeni.mp4", 90)]), [PathBuf::from("C:/izle/yeni.mp4")]);
        assert!(w.look(d, vec![f("eski.jpg", 5), f("yeni.mp4", 90)]).is_empty(), "once");
        // an old file that is saved again is new
        assert!(w.look(d, vec![f("eski.jpg", 6)]).is_empty());
        assert_eq!(w.look(d, vec![f("eski.jpg", 6)]).len(), 1);
        assert_eq!(w.taken, 2);
        assert!(w.look(Path::new("C:/baska"), vec![f("x.jpg", 1)]).is_empty() && w.taken == 0);
        // an empty file is one that has only just begun
        assert!(w.look(Path::new("C:/baska"), vec![f("x.jpg", 1), f("bos.jpg", 0)]).is_empty());
        assert!(w.look(Path::new("C:/baska"), vec![f("x.jpg", 1), f("bos.jpg", 0)]).is_empty());
    }
}
