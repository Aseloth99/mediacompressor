//! The computer stays awake while it works, and may rest afterwards.
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetSuspendState, SetThreadExecutionState};

/// Holds sleep back until it is dropped; a thread of its own, because the wish belongs to the thread that says it.
pub struct Awake(Option<std::sync::mpsc::Sender<()>>);

impl Awake {
    pub fn new() -> Awake {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let ok = std::thread::Builder::new().name("mc-awake".into()).spawn(move || {
            // SAFETY: plain flags for this thread.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            let _ = rx.recv();
            // SAFETY: as above; the end of the thread would take the wish back as well.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        });
        Awake(ok.is_ok().then_some(tx))
    }
}

impl Default for Awake {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.0.take();
    }
}

pub fn sleep_now() -> bool {
    // SAFETY: a plain call; open programs are asked as with the start menu's "Sleep".
    unsafe { SetSuspendState(false, false, false) }
}

/// Shuts down in a minute; Windows says so and `shutdown /a` (or `cancel_shut_down`) takes it back.
pub fn shut_down_soon() -> bool {
    shutdown(&["/s", "/t", "60"])
}

pub fn cancel_shut_down() -> bool {
    shutdown(&["/a"])
}

fn shutdown(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("System32").join("shutdown.exe");
    std::process::Command::new(exe).args(args).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success())
}
