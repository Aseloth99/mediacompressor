//! ffmpeg as a child: no window, never left behind, stopped or paused at once.
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, NORMAL_PRIORITY_CLASS, PROCESS_CREATION_FLAGS, TerminateProcess};

#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    Stopped,
    /// It could not even be started.
    Start(String),
    /// The last lines ffmpeg said.
    Ffmpeg(String),
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fail::Stopped => write!(f, "stopped"),
            Fail::Start(e) => write!(f, "ffmpeg could not be started: {e}"),
            Fail::Ffmpeg(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Fail {}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: *mut std::ffi::c_void) -> i32;
    fn NtResumeProcess(process: *mut std::ffi::c_void) -> i32;
}

/// Stops and pauses everything one file is doing. Clones are the same switch.
#[derive(Clone, Default)]
pub struct Control(Arc<Inner>);

#[derive(Default)]
struct Inner {
    stopped: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    paused: bool,
    next: u64,
    running: Vec<(u64, OwnedHandle)>,
}

impl Control {
    pub fn new() -> Control {
        Control::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        for (_, h) in &self.state().running {
            // SAFETY: a handle we own, open until it leaves the list. A paused process ends as well.
            let _ = unsafe { TerminateProcess(HANDLE(h.as_raw_handle()), 1) };
        }
    }

    pub fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    pub fn pause(&self, on: bool) {
        let mut s = self.state();
        if s.paused == on {
            return;
        }
        s.paused = on;
        for (_, h) in &s.running {
            // SAFETY: as in `stop`.
            unsafe { if on { NtSuspendProcess(h.as_raw_handle()) } else { NtResumeProcess(h.as_raw_handle()) } };
        }
    }

    pub fn paused(&self) -> bool {
        self.state().paused
    }

    /// Waits while paused; false when it was stopped.
    pub fn go_on(&self) -> bool {
        while self.paused() && !self.stopped() {
            std::thread::sleep(Duration::from_millis(100));
        }
        !self.stopped()
    }

    fn watch(&self, child: &Child) -> Watched<'_> {
        let mut s = self.state();
        s.next += 1;
        let id = s.next;
        if let Ok(h) = std::os::windows::io::AsHandle::as_handle(child).try_clone_to_owned() {
            if self.stopped() {
                // SAFETY: as in `stop`.
                let _ = unsafe { TerminateProcess(HANDLE(h.as_raw_handle()), 1) };
            } else if s.paused {
                // SAFETY: as in `stop`.
                unsafe { NtSuspendProcess(h.as_raw_handle()) };
            }
            s.running.push((id, h));
        }
        Watched(self, id)
    }
}

struct Watched<'a>(&'a Control, u64);

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        self.0.state().running.retain(|(id, _)| *id != self.1);
    }
}

/// Every child is in it; it ends with this program, however this program ends.
fn job() -> Option<HANDLE> {
    static JOB: OnceLock<Option<OwnedHandle>> = OnceLock::new();
    let h = JOB.get_or_init(|| {
        // SAFETY: a new job object with one documented limit set.
        unsafe {
            let h = CreateJobObjectW(None, None).ok()?;
            let owned = OwnedHandle::from_raw_handle(h.0);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(h, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32).ok()?;
            Some(owned)
        }
    });
    h.as_ref().map(|h| HANDLE(h.as_raw_handle()))
}

/// How much of the computer the long encodings take from other programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// The computer stays usable while it works.
    Low,
    Normal,
    /// For measuring on a busy computer.
    High,
}

static PRIORITY: AtomicU8 = AtomicU8::new(0);

pub fn set_priority(p: Priority) {
    PRIORITY.store(p as u8, Ordering::Relaxed);
}

/// What somebody waits for (looking into a file, a picture of it, trying pieces) is never put behind other programs, and
/// neither is what the graphics card does: it takes little of the processor, but on a busy computer it would starve.
fn class(long: bool) -> PROCESS_CREATION_FLAGS {
    match PRIORITY.load(Ordering::Relaxed) {
        2 => ABOVE_NORMAL_PRIORITY_CLASS,
        0 if long => BELOW_NORMAL_PRIORITY_CLASS,
        _ => NORMAL_PRIORITY_CLASS,
    }
}

fn on_card(args: &[String]) -> bool {
    args.iter().any(|a| ["_nvenc", "_amf", "_qsv"].iter().any(|e| a.ends_with(e)))
}

fn start(exe: &Path, args: &[String], long: bool) -> Result<Child, Fail> {
    let child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW.0 | class(long).0)
        .spawn()
        .map_err(|e| Fail::Start(e.to_string()))?;
    if let Some(j) = job() {
        // SAFETY: both handles are open.
        let _ = unsafe { AssignProcessToJobObject(j, HANDLE(child.as_raw_handle())) };
    }
    Ok(child)
}

/// The last lines of what it complains about, read while it runs (a full pipe would stop it).
fn listen(child: &mut Child) -> std::thread::JoinHandle<String> {
    let err = child.stderr.take();
    std::thread::spawn(move || {
        let mut last: VecDeque<String> = VecDeque::new();
        let Some(err) = err else { return String::new() };
        let mut r = BufReader::new(err);
        let mut line = vec![];
        while r.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            let t = String::from_utf8_lossy(&line).trim().to_string();
            if !t.is_empty() {
                last.push_back(t);
            }
            if last.len() > 12 {
                last.pop_front();
            }
            line.clear();
        }
        Vec::from(last).join("\n")
    })
}

fn finish(mut child: Child, said: std::thread::JoinHandle<String>, control: &Control) -> Result<String, Fail> {
    let status = child.wait().map_err(|e| Fail::Start(e.to_string()))?;
    let said = said.join().unwrap_or_default();
    if control.stopped() {
        return Err(Fail::Stopped);
    }
    if status.success() {
        return Ok(said);
    }
    Err(Fail::Ffmpeg(if said.is_empty() { format!("exit code {}", status.code().unwrap_or(-1)) } else { said }))
}

/// Where an encoding is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tick {
    /// Seconds of the result that are done.
    pub seconds: f64,
    /// Times real time.
    pub speed: Option<f64>,
    pub bytes: u64,
}

/// Runs it to its end. `args` say `-progress pipe:1`; `tick` hears about twice a second and ends the work with false.
pub fn run(exe: &Path, args: &[String], control: &Control, tick: &mut dyn FnMut(Tick) -> bool) -> Result<String, Fail> {
    if !control.go_on() {
        return Err(Fail::Stopped);
    }
    let mut child = start(exe, args, !on_card(args))?;
    let watched = control.watch(&child);
    let said = listen(&mut child);
    let mut now = Tick::default();
    let mut ended = false;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k {
                "out_time_us" => now.seconds = v.parse::<f64>().map_or(now.seconds, |us| (us / 1e6).max(0.0)),
                "total_size" => now.bytes = v.parse().unwrap_or(now.bytes),
                "speed" => now.speed = v.trim_end_matches('x').trim().parse().ok(),
                "progress" if !ended && !tick(now) => {
                    ended = true;
                    let _ = child.kill();
                }
                _ => {}
            }
        }
    }
    let r = finish(child, said, control);
    drop(watched);
    if ended && !control.stopped() { Err(Fail::Ffmpeg(ENDED.into())) } else { r }
}

/// What `run` returns when `tick` said stop.
pub const ENDED: &str = "ended early";

/// Everything it writes to its output.
pub fn capture(exe: &Path, args: &[String], control: &Control, timeout: Duration) -> Result<Vec<u8>, Fail> {
    both(exe, args, control, timeout).map(|(out, _)| out)
}

/// Its output and the last lines of its messages.
pub fn both(exe: &Path, args: &[String], control: &Control, timeout: Duration) -> Result<(Vec<u8>, String), Fail> {
    if control.stopped() {
        return Err(Fail::Stopped);
    }
    let mut child = start(exe, args, false)?;
    let watched = control.watch(&child);
    let said = listen(&mut child);
    let late = Arc::new(AtomicBool::new(false));
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let guard = std::os::windows::io::AsHandle::as_handle(&child).try_clone_to_owned().ok().map(|h| {
        let late = late.clone();
        std::thread::spawn(move || {
            if wait.recv_timeout(timeout) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                late.store(true, Ordering::SeqCst);
                // SAFETY: our own duplicate of the handle.
                let _ = unsafe { TerminateProcess(HANDLE(h.as_raw_handle()), 1) };
            }
        })
    });
    let mut out = vec![];
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_end(&mut out);
    }
    let r = finish(child, said, control);
    drop((watched, done));
    if let Some(g) = guard {
        let _ = g.join();
    }
    if late.load(Ordering::SeqCst) {
        return Err(Fail::Ffmpeg("no answer in time".into()));
    }
    r.map(|said| (out, said))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn cmd() -> std::path::PathBuf {
        std::env::var_os("ComSpec").unwrap().into()
    }

    #[test]
    fn progress_is_read_and_an_error_is_told() {
        let mut seen = vec![];
        let a = args(&["/c", "echo out_time_us=1500000& echo speed=2.5x& echo total_size=77& echo progress=continue"]);
        run(&cmd(), &a, &Control::new(), &mut |t| {
            seen.push(t);
            true
        })
        .unwrap();
        assert_eq!(seen, [Tick { seconds: 1.5, speed: Some(2.5), bytes: 77 }]);
        let e = run(&cmd(), &args(&["/c", "echo bozuk dosya 1>&2& exit /b 3"]), &Control::new(), &mut |_| true).unwrap_err();
        assert!(matches!(&e, Fail::Ffmpeg(t) if t.contains("bozuk dosya")), "{e:?}");
        assert!(matches!(run(Path::new("C:/yok/ffmpeg.exe"), &[], &Control::new(), &mut |_| true), Err(Fail::Start(_))));
    }

    #[test]
    fn stopping_ends_it_at_once_even_when_paused() {
        for pause in [false, true] {
            let c = Control::new();
            let other = c.clone();
            let t = Instant::now();
            let h = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                other.pause(pause);
                std::thread::sleep(Duration::from_millis(100));
                other.stop();
            });
            let r = run(Path::new("C:/Windows/System32/PING.EXE"), &args(&["-n", "60", "127.0.0.1"]), &c, &mut |_| true);
            h.join().unwrap();
            assert_eq!(r, Err(Fail::Stopped));
            assert!(t.elapsed() < Duration::from_secs(20));
        }
    }

    #[test]
    fn silence_ends_with_the_timeout() {
        let r = capture(Path::new("C:/Windows/System32/PING.EXE"), &args(&["-n", "60", "127.0.0.1"]), &Control::new(), Duration::from_millis(500));
        assert!(matches!(r, Err(Fail::Ffmpeg(t)) if t.contains("in time")));
    }
}
