//! The queue and the work: files are looked into, their results are reckoned beforehand, and a run writes them. The
//! window and the command line both sit on top of this.
pub mod files;
pub mod item;
pub mod power;
mod preview;
mod work;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use work::End;

use mc_core::eta::{self, JobEta, Smoother};
use mc_core::job::{OnExists, Overrides, Settings};
use mc_core::kinds::{self, Filter, Kind};
use mc_core::names::{self, Names, Where};
use mc_video::encoders::{Card, best_family, cards};
use mc_video::{Control, Encoders, Family, Tools};
use serde::Serialize;

pub use item::{Facts, Guess, HintFor, Item, Look, Made, Outcome, Status, Trouble, View};

/// Files beyond the ones on screen whose size is reckoned beforehand; the rest is judged by them.
const GUESS_IMAGES: usize = 60;
const GUESS_VIDEOS: usize = 12;
/// Removed files the window can still be told about one by one.
const GONE_KEPT: usize = 5000;

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub place: Where,
    /// Added to a name when the result would lie on its own source (" - küçük").
    pub suffix: String,
    pub on_exists: OnExists,
    pub keep_dates: bool,
    /// Only these; None = everything that waits.
    pub only: Option<Vec<u64>>,
    /// Other settings than the list's (a preset chosen in Explorer).
    pub settings: Option<Settings>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub files: usize,
    pub done: usize,
    pub kept: usize,
    pub skipped: usize,
    pub failed: usize,
    pub stopped: usize,
    /// Of the files that were written or kept.
    pub before: u64,
    pub after: u64,
    pub took: f64,
    /// Where the results are (the folder of the first one).
    pub folder: Option<PathBuf>,
    /// The user ended it.
    pub ended: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub paused: bool,
    pub stopping: bool,
    pub done: f64,
    pub left: Option<f64>,
    pub took: f64,
    pub so_far: Summary,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub files: usize,
    pub waiting: usize,
    pub bytes: u64,
    /// What the waiting files are and will be, as far as it is known.
    pub waiting_bytes: u64,
    pub guess: Option<u64>,
    pub guessing: bool,
}

/// `Changes` in src/lib/api.ts: what is new since the window asked last.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub rev: u64,
    /// `items` is the whole list.
    pub full: bool,
    pub items: Vec<View>,
    pub gone: Vec<u64>,
    pub totals: Totals,
    pub run: Option<RunView>,
    pub last: Option<Summary>,
    pub adding: bool,
}

struct Run {
    plan: Plan,
    settings: Settings,
    names: Names,
    waiting: [VecDeque<u64>; 3],
    active: HashMap<u64, Control>,
    lanes: [usize; 3],
    number: HashMap<u64, usize>,
    eta: JobEta,
    smooth: Smoother,
    paused: Option<Instant>,
    rested: f64,
    began: Instant,
    stopping: bool,
    so_far: Summary,
}

#[derive(Default)]
struct State {
    items: Vec<Item>,
    gone: VecDeque<(u64, u64)>,
    known: HashSet<String>,
    next: u64,
    settings: Settings,
    guess: bool,
    front: Vec<u64>,
    guessing: HashMap<u64, Control>,
    run: Option<Run>,
    last: Option<Summary>,
    adding: usize,
}

impl State {
    fn at(&self, id: u64) -> Option<usize> {
        self.items.binary_search_by_key(&id, |i| i.id).ok()
    }

    fn item(&mut self, id: u64) -> Option<&mut Item> {
        let n = self.at(id)?;
        self.items.get_mut(n)
    }
}

type OnEnd = Box<dyn Fn(Summary) + Send + Sync>;

pub struct Engine {
    state: Mutex<State>,
    wake: Condvar,
    rev: AtomicU64,
    encoders: Mutex<Option<Arc<Encoders>>>,
    cards: OnceLock<Vec<Card>>,
    temp: PathBuf,
    quit: AtomicBool,
    clock: Instant,
    on_end: OnEnd,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn slot(k: Kind) -> usize {
    k as usize
}

const KINDS: [Kind; 3] = [Kind::Image, Kind::Video, Kind::Audio];

static CALM: AtomicBool = AtomicBool::new(true);

/// Whether the work runs behind everything else the user does (it does unless told otherwise); holds from the next file on.
pub fn set_calm(on: bool) {
    CALM.store(on, Ordering::Relaxed);
    mc_video::proc::set_priority(if on { mc_video::proc::Priority::Low } else { mc_video::proc::Priority::Normal });
}

/// This thread takes its place behind the other programs (also while the app is moved ahead for a moment because its
/// window opens), or beside them.
fn step_back() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_NORMAL};
    let p = if CALM.load(Ordering::Relaxed) { THREAD_PRIORITY_LOWEST } else { THREAD_PRIORITY_NORMAL };
    // SAFETY: the pseudo handle of this very thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), p) };
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Photos at the same time: one per core but two, and one for every 1.5 GB of memory.
fn image_lanes() -> usize {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says its own size.
    let total = if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { m.ullTotalPhys } else { 8 << 30 };
    let by_memory = (total / (3 << 29)).max(1) as usize;
    cores().saturating_sub(2).clamp(1, 12).min(by_memory)
}

impl Engine {
    /// `temp`: a folder of its own for pieces and part files; `on_end` hears about every finished run.
    pub fn new(temp: PathBuf, settings: Settings, guess: bool, on_end: OnEnd) -> Arc<Engine> {
        let e = Arc::new(Engine {
            state: Mutex::new(State { settings, guess, next: 1, ..State::default() }),
            wake: Condvar::new(),
            rev: AtomicU64::new(1),
            encoders: Mutex::default(),
            cards: OnceLock::new(),
            temp,
            quit: AtomicBool::new(false),
            clock: Instant::now(),
            on_end,
        });
        let start = |name: &str, f: fn(&Engine)| {
            let e = e.clone();
            let _ = std::thread::Builder::new().name(format!("mc-{name}")).spawn(move || {
                step_back();
                f(&e);
            });
        };
        for _ in 0..3 {
            start("look", Engine::look_loop);
        }
        for _ in 0..(cores() / 4).clamp(1, 4) {
            start("guess", |e| e.guess_loop(Kind::Image));
        }
        start("guess-video", |e| e.guess_loop(Kind::Video));
        for _ in 0..image_lanes() {
            start("image", |e| e.work_loop(Kind::Image));
        }
        for _ in 0..4 {
            start("video", |e| e.work_loop(Kind::Video));
        }
        for _ in 0..2 {
            start("audio", |e| e.work_loop(Kind::Audio));
        }
        e
    }

    fn bump(&self) -> u64 {
        self.rev.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// Ends all threads and children; the engine is of no use afterwards.
    pub fn shut_down(&self) {
        self.quit.store(true, Ordering::SeqCst);
        self.stop();
        let s = lock(&self.state);
        s.guessing.values().for_each(Control::stop);
        drop(s);
        self.wake.notify_all();
    }

    pub fn rev(&self) -> u64 {
        self.rev.load(Ordering::SeqCst)
    }

    // ---------------------------------------------------------------- ffmpeg

    /// ffmpeg was found (or fetched); films that waited for it are looked into now.
    pub fn set_tools(&self, t: Option<Tools>) {
        *lock(&self.encoders) = t.map(|t| Arc::new(Encoders::new(t)));
        let mut s = lock(&self.state);
        for i in &mut s.items {
            if i.kind != Kind::Image && matches!(i.look, Look::Bad(_)) {
                i.look = Look::Not;
                i.rev = self.bump();
            }
        }
        self.bump();
        self.wake.notify_all();
    }

    pub fn encoders(&self) -> Option<Arc<Encoders>> {
        lock(&self.encoders).clone()
    }

    pub fn cards(&self) -> &[Card] {
        self.cards.get_or_init(cards)
    }

    /// Takes seconds the first time.
    pub fn families(&self) -> Vec<Family> {
        self.encoders().map(|e| e.families()).unwrap_or_default()
    }

    /// What "auto", "nvenc", "cpu" ... means on this computer.
    pub fn family(&self, wish: &str) -> Family {
        let works = self.families();
        match Family::parse(wish) {
            Some(f) if works.contains(&f) => f,
            Some(Family::Cpu) => Family::Cpu,
            _ => best_family(self.cards(), &works),
        }
    }

    // ---------------------------------------------------------------- the list

    pub fn apply(&self, settings: Settings, guess: bool) {
        let mut s = lock(&self.state);
        if s.settings == settings && s.guess == guess {
            return;
        }
        let changed = s.settings != settings;
        (s.settings, s.guess) = (settings, guess);
        if changed {
            let s = &mut *s;
            for i in &mut s.items {
                i.rev = self.bump();
                // an estimate for the old settings is of no use to anybody
                if let Some(c) = s.guessing.get(&i.id) {
                    c.stop();
                }
            }
        }
        self.bump();
        self.wake.notify_all();
    }

    /// Adds files and folders; how many are new. Reading big folders takes its time: not for the window's own thread.
    pub fn add(&self, sources: &[PathBuf], filter: Filter, deep: bool, out: Option<&Path>) -> Vec<u64> {
        lock(&self.state).adding += 1;
        self.bump();
        let found: Vec<(PathBuf, Kind, u64)> = names::collect(sources, out, filter, deep)
            .into_iter()
            .filter_map(|p| Some((kinds::kind_of(&p)?, p.metadata().ok()?.len(), p)))
            .map(|(k, n, p)| (p, k, n))
            .collect();
        let mut s = lock(&self.state);
        let s = &mut *s;
        s.adding -= 1;
        let mut new = vec![];
        for (path, kind, bytes) in found {
            if !s.known.insert(names::key(&path)) {
                // it was done before and is given again: it waits again
                if let Some(i) = s.items.iter_mut().find(|i| i.status.is_over() && names::key(&i.path) == names::key(&path)) {
                    reset(i, bytes);
                    i.rev = self.bump();
                    new.push(i.id);
                }
                continue;
            }
            let id = s.next;
            s.next += 1;
            let mut i = Item::new(id, path, kind, bytes);
            i.rev = self.bump();
            s.items.push(i);
            new.push(id);
        }
        // files that come while it works are done as well
        if let Some(run) = s.run.as_mut().filter(|r| r.plan.only.is_none() && !r.stopping) {
            for id in &new {
                let Ok(n) = s.items.binary_search_by_key(id, |i| i.id) else { continue };
                let i = &s.items[n];
                run.waiting[slot(i.kind)].push_back(*id);
                let n = run.eta.add(i.kind, i.bytes);
                run.number.insert(*id, n);
                run.so_far.files += 1;
            }
        }
        self.bump();
        self.wake.notify_all();
        new
    }

    /// Takes files off the list; one that is being worked on is stopped.
    pub fn remove(&self, ids: &[u64]) {
        let mut s = lock(&self.state);
        for id in ids {
            let Some(n) = s.at(*id) else { continue };
            if let Some(c) = s.run.as_ref().and_then(|r| r.active.get(id)) {
                c.stop();
            }
            if let Some(c) = s.guessing.get(id) {
                c.stop();
            }
            let i = s.items.remove(n);
            s.known.remove(&names::key(&i.path));
            if let Some(r) = &mut s.run {
                let before = r.waiting[slot(i.kind)].len();
                r.waiting[slot(i.kind)].retain(|w| w != id);
                if r.waiting[slot(i.kind)].len() < before {
                    r.so_far.files -= 1;
                    if let Some(n) = r.number.get(id) {
                        r.eta.finished(*n, eta::Outcome::Skipped, self.now());
                    }
                }
            }
            s.gone.push_back((self.bump(), *id));
        }
        while s.gone.len() > GONE_KEPT {
            s.gone.pop_front();
        }
        self.bump();
        let ended = self.end_if_over(&mut s);
        drop(s);
        self.tell(ended);
        self.wake.notify_all();
    }

    /// Everything, or only what is finished.
    pub fn clear(&self, only_finished: bool) {
        let ids: Vec<u64> = lock(&self.state).items.iter().filter(|i| !only_finished || i.status.is_over()).map(|i| i.id).collect();
        self.remove(&ids);
        let mut s = lock(&self.state);
        if s.run.is_none() {
            s.last = None;
        }
        self.bump();
    }

    pub fn set_overrides(&self, ids: &[u64], change: impl Fn(&mut Overrides)) {
        let mut s = lock(&self.state);
        for id in ids {
            let stop = s.guessing.get(id).cloned();
            let Some(i) = s.item(*id) else { continue };
            let before = i.overrides.clone();
            change(&mut i.overrides);
            if i.overrides == before {
                continue;
            }
            // a finished file with other wishes is worth another go
            if i.status.is_over() {
                let bytes = i.bytes;
                reset(i, bytes);
            }
            i.rev = self.bump();
            if let Some(c) = stop {
                c.stop();
            }
        }
        self.bump();
        self.wake.notify_all();
    }

    /// Failed, stopped or finished files wait again.
    pub fn again(&self, ids: &[u64]) {
        let mut s = lock(&self.state);
        for id in ids {
            if let Some(i) = s.item(*id).filter(|i| i.status.is_over()) {
                let bytes = i.path.metadata().map_or(i.bytes, |m| m.len());
                reset(i, bytes);
                i.rev = self.bump();
            }
        }
        self.bump();
        self.wake.notify_all();
    }

    /// The files on screen: they are looked at first.
    pub fn front(&self, ids: Vec<u64>) {
        lock(&self.state).front = ids;
        self.wake.notify_all();
    }

    pub fn item(&self, id: u64) -> Option<Item> {
        let s = lock(&self.state);
        s.at(id).map(|n| s.items[n].clone())
    }

    pub fn settings(&self) -> Settings {
        lock(&self.state).settings.clone()
    }

    /// A folder of its own for pieces.
    pub fn temp(&self) -> &Path {
        &self.temp
    }

    /// How far the run is (0-100), for the tray and the taskbar.
    pub fn percent(&self) -> u32 {
        lock(&self.state).run.as_ref().map_or(0, |r| (r.eta.fraction() * 100.0) as u32)
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.state).items.is_empty()
    }

    pub fn is_running(&self) -> bool {
        lock(&self.state).run.is_some()
    }

    // ---------------------------------------------------------------- what the window sees

    pub fn changes(&self, since: u64) -> Changes {
        let mut s = lock(&self.state);
        let rev = self.rev();
        let full = since == 0 || since > rev || (s.gone.len() >= GONE_KEPT && s.gone.front().is_some_and(|(r, _)| *r > since));
        let items = s.items.iter().filter(|i| full || i.rev > since).map(|i| item::view(i, &s.settings)).collect();
        let gone = if full { vec![] } else { s.gone.iter().filter(|(r, _)| *r > since).map(|(_, id)| *id).collect() };
        let now = self.now();
        let run = s.run.as_mut().map(|r| {
            let left = r.eta.remaining();
            if r.paused.is_some() {
                r.eta.paused_until(now);
            }
            RunView {
                paused: r.paused.is_some(),
                stopping: r.stopping,
                done: r.eta.fraction(),
                left: if r.paused.is_some() { None } else { r.smooth.update(left, now) },
                took: r.began.elapsed().as_secs_f64() - r.rested - r.paused.map_or(0.0, |p| p.elapsed().as_secs_f64()),
                so_far: r.so_far.clone(),
            }
        });
        Changes { rev, full, items, gone, totals: totals(&s), run, last: s.last.clone(), adding: s.adding > 0 }
    }

    // ---------------------------------------------------------------- the run

    /// Starts working on everything that waits; how many files that is.
    pub fn start(&self, plan: Plan) -> usize {
        let mut s = lock(&self.state);
        let s = &mut *s;
        if s.run.is_some() {
            return 0;
        }
        let chosen = |i: &Item| i.status == Status::Waiting && plan.only.as_ref().is_none_or(|o| o.contains(&i.id));
        let list: Vec<&Item> = s.items.iter().filter(|i| chosen(i)).collect();
        if list.is_empty() {
            return 0;
        }
        let settings = plan.settings.clone().unwrap_or_else(|| s.settings.clone());
        let named: Vec<(PathBuf, names::Exts)> = list.iter().map(|i| (i.path.clone(), work::exts(i, &settings))).collect();
        let mut waiting: [VecDeque<u64>; 3] = Default::default();
        for i in &list {
            waiting[slot(i.kind)].push_back(i.id);
        }
        let now = self.now();
        let mut eta = JobEta::new(list.iter().map(|i| (i.kind, i.bytes)), now);
        eta.parallel = true;
        let n = list.len();
        s.run = Some(Run {
            names: Names::new(plan.place.clone(), &named),
            settings,
            plan,
            number: list.iter().enumerate().map(|(n, i)| (i.id, n)).collect(),
            waiting,
            active: HashMap::new(),
            lanes: [0; 3],
            eta,
            smooth: Smoother::default(),
            paused: None,
            rested: 0.0,
            began: Instant::now(),
            stopping: false,
            so_far: Summary { files: n, ..Summary::default() },
        });
        s.last = None;
        // the estimates make room
        s.guessing.values().for_each(Control::stop);
        self.bump();
        self.wake.notify_all();
        n
    }

    pub fn pause(&self, on: bool) {
        let mut s = lock(&self.state);
        let now = self.now();
        let Some(r) = s.run.as_mut().filter(|r| r.paused.is_some() != on && !r.stopping) else { return };
        r.active.values().for_each(|c| c.pause(on));
        if on {
            r.paused = Some(Instant::now());
        } else if let Some(p) = r.paused.take() {
            let rest = p.elapsed().as_secs_f64();
            r.rested += rest;
            r.eta.paused_until(now);
            let active: Vec<u64> = r.active.keys().copied().collect();
            for id in active {
                if let Some(i) = s.item(id) {
                    i.paused_for += rest;
                }
            }
        }
        self.bump();
        self.wake.notify_all();
    }

    /// Ends the run: what is being worked on is stopped, the rest keeps waiting.
    pub fn stop(&self) {
        let mut s = lock(&self.state);
        if let Some(r) = &mut s.run {
            r.stopping = true;
            r.so_far.ended = true;
            r.waiting.iter_mut().for_each(VecDeque::clear);
            r.active.values().for_each(Control::stop);
        }
        self.bump();
        let ended = self.end_if_over(&mut s);
        drop(s);
        self.tell(ended);
        self.wake.notify_all();
    }

    /// Leaves out one file; the run goes on.
    pub fn stop_item(&self, id: u64) {
        let mut s = lock(&self.state);
        let now = self.now();
        if let Some(r) = &mut s.run {
            if let Some(c) = r.active.get(&id) {
                c.stop();
            } else if let Some(w) = r.waiting.iter_mut().find(|w| w.contains(&id)) {
                w.retain(|i| *i != id);
                r.so_far.stopped += 1;
                if let Some(n) = r.number.get(&id) {
                    r.eta.finished(*n, eta::Outcome::Skipped, now);
                }
                if let Some(i) = s.item(id) {
                    i.status = Status::Stopped;
                    i.rev = self.bump();
                }
            }
        }
        self.bump();
        let ended = self.end_if_over(&mut s);
        drop(s);
        self.tell(ended);
    }

    fn end_if_over(&self, s: &mut State) -> Option<Summary> {
        let over = s.run.as_ref().is_some_and(|r| r.active.is_empty() && r.waiting.iter().all(VecDeque::is_empty));
        if !over {
            return None;
        }
        let r = s.run.take()?;
        let mut sum = r.so_far;
        sum.took = r.began.elapsed().as_secs_f64() - r.rested - r.paused.map_or(0.0, |p| p.elapsed().as_secs_f64());
        s.last = Some(sum.clone());
        self.bump();
        Some(sum)
    }

    fn tell(&self, ended: Option<Summary>) {
        if let Some(sum) = ended {
            (self.on_end)(sum);
        }
    }

    // ---------------------------------------------------------------- threads

    fn wait<'a>(&self, s: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.wake.wait_timeout(s, Duration::from_secs(5)).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0)
    }

    fn look_loop(&self) {
        let mut s = lock(&self.state);
        while !self.quit.load(Ordering::SeqCst) {
            let front = std::mem::take(&mut s.front);
            let next = front.iter().filter_map(|id| s.at(*id)).chain(0..s.items.len()).find(|n| s.items[*n].look == Look::Not);
            s.front = front;
            let Some(n) = next else {
                s = self.wait(s);
                continue;
            };
            let i = &mut s.items[n];
            i.look = Look::Now;
            let (id, path, kind) = (i.id, i.path.clone(), i.kind);
            drop(s);
            let (look, info) = self.look_into(&path, kind);
            s = lock(&self.state);
            if let Some(i) = s.item(id) {
                (i.look, i.info) = (look, info);
                i.rev = self.bump();
            }
            self.wake.notify_all();
        }
    }

    fn guess_loop(&self, kind: Kind) {
        let mut s = lock(&self.state);
        while !self.quit.load(Ordering::SeqCst) {
            let Some(n) = (s.guess && s.run.is_none()).then(|| next_guess(&s, kind)).flatten() else {
                s = self.wait(s);
                continue;
            };
            let general = s.settings.clone();
            let i = &mut s.items[n];
            i.guessing = true;
            i.rev = self.bump();
            let (id, essence, control) = (i.id, i.essence(&general), Control::new());
            let i = i.clone();
            s.guessing.insert(id, control.clone());
            drop(s);
            let g = self.guess(&i, &general, &essence, &control);
            s = lock(&self.state);
            s.guessing.remove(&id);
            if let Some(i) = s.item(id) {
                i.guessing = false;
                if let Some(g) = g {
                    i.guess = Some(g);
                }
                i.rev = self.bump();
            }
        }
    }

    fn lanes(&self, kind: Kind, s: &Settings) -> usize {
        match kind {
            Kind::Image => image_lanes(),
            Kind::Audio => 2,
            // NVIDIA's bigger cards have two encoders; the processor's encoders use all cores for one film
            Kind::Video if s.parallel_videos > 0 => s.parallel_videos as usize,
            Kind::Video => if self.family(&s.gpu) == Family::Nvenc { 2 } else { 1 },
        }
    }

    fn work_loop(&self, kind: Kind) {
        let k = slot(kind);
        let mut lanes = None;
        let mut s = lock(&self.state);
        while !self.quit.load(Ordering::SeqCst) {
            let ready = |s: &State| s.run.as_ref().is_some_and(|r| r.paused.is_none() && !r.waiting[k].is_empty() && lanes.is_none_or(|l| r.lanes[k] < l));
            if !ready(&s) {
                if s.run.is_none() {
                    lanes = None;
                }
                s = self.wait(s);
                continue;
            }
            // asking the graphics card takes a moment the first time: not while everybody waits for the lock
            let Some(l) = lanes else {
                let Some(settings) = s.run.as_ref().map(|r| r.settings.clone()) else { continue };
                drop(s);
                lanes = Some(self.lanes(kind, &settings));
                s = lock(&self.state);
                continue;
            };
            let _ = l;
            let Some(task) = self.take(&mut s, k) else { continue };
            step_back();
            drop(s);
            let end = self.work(&task);
            s = lock(&self.state);
            let ended = self.finish(&mut s, k, &task, end);
            if ended.is_some() {
                lanes = None;
            }
            drop(s);
            self.tell(ended);
            self.wake.notify_all();
            s = lock(&self.state);
        }
    }

    fn take(&self, s: &mut State, k: usize) -> Option<work::Task> {
        let now = self.now();
        let State { items, run, .. } = s;
        let run = run.as_mut()?;
        let id = run.waiting[k].pop_front()?;
        let n = items.binary_search_by_key(&id, |i| i.id).ok()?;
        let i = &mut items[n];
        i.status = Status::Working;
        (i.done, i.speed, i.started, i.paused_for, i.outcome, i.trouble) = (0.0, None, Some(Instant::now()), 0.0, None, None);
        i.rev = self.bump();
        let control = Control::new();
        run.lanes[k] += 1;
        run.active.insert(id, control.clone());
        if let Some(n) = run.number.get(&id) {
            run.eta.started(*n, now);
        }
        let exts = work::exts(i, &run.settings);
        let number = run.number.get(&id).copied().unwrap_or(usize::MAX);
        let dst = run.names.claim(number, &i.path, &exts);
        Some(work::Task {
            id,
            settings: run.settings.for_file(&i.overrides),
            make: i.make(&run.settings),
            trim: i.trim(),
            hint: i.guess_for(&run.settings).map_or(HintFor::None, |g| g.hint.clone()),
            other_wishes: i.made.as_ref().is_some_and(|m| m.overrides != i.overrides || m.settings != i.essence(&run.settings)),
            item: i.clone(),
            place: run.plan.place.clone(),
            suffix: run.plan.suffix.clone(),
            on_exists: run.plan.on_exists,
            keep_dates: run.plan.keep_dates,
            exts,
            dst,
            control,
        })
    }

    fn finish(&self, s: &mut State, k: usize, t: &work::Task, end: End) -> Option<Summary> {
        let now = self.now();
        let before = t.item.bytes;
        if let Some(r) = &mut s.run {
            r.active.remove(&t.id);
            r.lanes[k] -= 1;
            let sum = &mut r.so_far;
            let what = match &end {
                End::Done(o) | End::Kept(o) => {
                    if matches!(end, End::Done(_)) { sum.done += 1 } else { sum.kept += 1 }
                    sum.before += before;
                    sum.after += o.bytes;
                    sum.folder = sum.folder.take().or_else(|| o.path.parent().map(Path::to_path_buf));
                    eta::Outcome::Done
                }
                End::Skipped(p) => {
                    sum.skipped += 1;
                    sum.folder = sum.folder.take().or_else(|| p.parent().map(Path::to_path_buf));
                    eta::Outcome::Skipped
                }
                End::Failed(_) => {
                    sum.failed += 1;
                    eta::Outcome::Failed
                }
                End::Stopped => {
                    sum.stopped += 1;
                    eta::Outcome::Skipped
                }
            };
            if let Some(n) = r.number.get(&t.id) {
                r.eta.finished(*n, what, now);
            }
        }
        let stopping = s.run.as_ref().is_some_and(|r| r.stopping);
        let rev = self.bump();
        let general = s.run.as_ref().map(|r| r.settings.clone());
        if let Some(i) = s.item(t.id) {
            if let (End::Done(o) | End::Kept(o), Some(g)) = (&end, &general) {
                i.made = Some(Made { path: o.path.clone(), settings: i.essence(g), overrides: i.overrides.clone() });
            }
            (i.done, i.speed) = (1.0, None);
            i.rev = rev;
            match end {
                End::Done(o) => (i.status, i.outcome) = (Status::Done, Some(o)),
                End::Kept(o) => (i.status, i.outcome) = (Status::Kept, Some(o)),
                End::Skipped(path) => {
                    let bytes = path.metadata().map_or(0, |m| m.len());
                    i.status = Status::Skipped;
                    i.outcome = Some(Outcome { path, bytes, w: 0, h: 0, score: None, how: String::new(), notes: vec![], took: 0.0 });
                }
                End::Failed(e) => (i.status, i.trouble) = (Status::Failed, Some(e)),
                // after "stop" the file waits for the next start; one that was left out stays out
                End::Stopped => (i.status, i.done) = (if stopping { Status::Waiting } else { Status::Stopped }, 0.0),
            }
        }
        self.end_if_over(s)
    }

    /// Progress of one file, from its worker.
    pub(crate) fn progress(&self, id: u64, p: mc_video::job::Progress) {
        let mut s = lock(&self.state);
        let now = self.now();
        if let Some(i) = s.item(id) {
            (i.phase, i.done, i.speed) = (p.phase, p.done, p.speed);
            i.rev = self.bump();
        }
        if let Some(r) = &mut s.run
            && let Some(n) = r.number.get(&id) {
                r.eta.progress(*n, p.done, now);
            }
    }
}

fn reset(i: &mut Item, bytes: u64) {
    if i.bytes != bytes {
        (i.bytes, i.look, i.info, i.guess) = (bytes, Look::Not, None, None);
    }
    if matches!(i.look, Look::Bad(_)) {
        i.look = Look::Not;
    }
    (i.status, i.done, i.outcome, i.trouble, i.started) = (Status::Waiting, 0.0, None, None, None);
}

/// The next file whose size is worth reckoning: what is on screen, then the first ones of the list.
fn next_guess(s: &State, kind: Kind) -> Option<usize> {
    let is = |i: &Item| if kind == Kind::Image { i.kind == Kind::Image } else { i.kind != Kind::Image };
    let open = |i: &Item| is(i) && i.status == Status::Waiting && !i.guessing && matches!(&i.look, Look::Is(f) if !f.offline) && i.guess_for(&s.settings).is_none();
    let on_screen = s.front.iter().filter_map(|id| s.at(*id)).find(|n| open(&s.items[*n]));
    let most = if kind == Kind::Image { GUESS_IMAGES } else { GUESS_VIDEOS };
    on_screen.or_else(|| {
        let mut seen = 0;
        for (n, i) in s.items.iter().enumerate().filter(|(_, i)| is(i) && i.status == Status::Waiting) {
            if open(i) {
                return Some(n);
            }
            seen += 1;
            if seen >= most {
                break;
            }
        }
        None
    })
}

fn totals(s: &State) -> Totals {
    let mut t = Totals { files: s.items.len(), ..Totals::default() };
    // of the reckoned files, per kind: before and after
    let mut known = [(0u64, 0u64); 3];
    let mut open = [0u64; 3];
    for i in &s.items {
        t.bytes += i.bytes;
        t.guessing |= i.guessing;
        if !matches!(i.status, Status::Waiting | Status::Working) {
            continue;
        }
        t.waiting += 1;
        t.waiting_bytes += i.bytes;
        match i.guess_for(&s.settings).filter(|g| !g.failed) {
            Some(g) => {
                known[slot(i.kind)].0 += i.bytes;
                known[slot(i.kind)].1 += g.bytes;
            }
            None => open[slot(i.kind)] += i.bytes,
        }
    }
    let all: Option<Vec<f64>> = KINDS.iter().map(|k| {
        let (k, (before, after)) = (slot(*k), known[slot(*k)]);
        match (open[k], before) {
            (0, _) => Some(after as f64),
            // the others are taken to shrink as these did; from a few files nothing is said
            (o, b) if b > 0 && b as f64 >= o as f64 * 0.05 => Some(after as f64 + o as f64 * (after as f64 / b as f64)),
            _ => None,
        }
    }).collect();
    t.guess = all.map(|v| v.iter().sum::<f64>() as u64).filter(|_| t.waiting > 0);
    t
}

#[cfg(test)]
mod tests;
