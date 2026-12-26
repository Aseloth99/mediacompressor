//! Pictures for the window: thumbnails of the queue, frames of a film, and the two sides of a comparison. They reach the
//! page through a scheme of our own (`http://media.localhost/<secret of this run>/…`): only what the app offers there
//! can be read, never a path the page made up.
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use mc_core::kinds::Kind;
use mc_video::Control;
use tauri::http::{Request, Response, StatusCode, header};

use crate::appstate::{AppState, lock};

pub const SCHEME: &str = "media";
/// Edge of a thumbnail (px): the list shows it at 44 logical px, up to 300 %.
const SMALL: u32 = 144;
const SMALL_KEPT: usize = 3000;
/// The sides of the last comparisons: the pictures in memory, and the pieces of films on the disk (often 50 MB each).
const SIDES_KEPT: usize = 12;
const FILMS_KEPT: usize = 4;
const WORKERS: usize = 4;
/// The window asks for a film in parts; no part is bigger.
const PART: u64 = 4 << 20;

#[derive(Clone)]
pub enum Side {
    Bytes(Arc<Vec<u8>>, &'static str),
    File(PathBuf, &'static str),
}

type Reply = Box<dyn FnOnce(Response<Vec<u8>>) + Send>;
type Task = Box<dyn FnOnce() + Send>;

pub struct Media {
    secret: String,
    /// Films before and after lie here.
    pub dir: PathBuf,
    next: AtomicU64,
    sides: Mutex<VecDeque<(String, Side)>>,
    small: Mutex<(HashMap<String, Arc<(Vec<u8>, &'static str)>>, VecDeque<String>)>,
    /// Nothing can be shown for these.
    blank: Mutex<HashSet<String>>,
    tasks: Arc<(Mutex<Vec<Task>>, Condvar)>,
    /// The comparison that is being made; a new one ends it.
    pub job: Mutex<Control>,
}

fn answer(status: StatusCode, mime: &str, body: Vec<u8>, keep: bool) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, if keep { "private, max-age=86400" } else { "no-store" })
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(body)
        .unwrap_or_default()
}

fn none() -> Response<Vec<u8>> {
    answer(StatusCode::NOT_FOUND, "text/plain", vec![], false)
}

/// "bytes=100-200" / "bytes=100-" of a file of `len` bytes: first and last byte.
fn range(text: &str, len: u64) -> Option<(u64, u64)> {
    let (from, to) = text.strip_prefix("bytes=")?.split(',').next()?.split_once('-')?;
    let (from, to) = match (from.trim().parse::<u64>().ok(), to.trim().parse::<u64>().ok()) {
        (Some(f), t) => (f, t.unwrap_or(u64::MAX)),
        // the last n bytes
        (None, Some(n)) if n > 0 => (len.saturating_sub(n), u64::MAX),
        _ => return None,
    };
    (from < len).then(|| (from, to.min(len - 1).min(from + PART - 1).max(from)))
}

fn serve(side: Side, asked: Option<&str>) -> Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let (path, mime) = match side {
        Side::Bytes(b, mime) => return answer(StatusCode::OK, mime, b.to_vec(), true),
        Side::File(p, mime) => (p, mime),
    };
    let Ok(mut f) = std::fs::File::open(&path) else { return none() };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut body = vec![];
    match asked.and_then(|t| range(t, len)) {
        Some((from, to)) => {
            if f.seek(SeekFrom::Start(from)).is_err() || f.take(to - from + 1).read_to_end(&mut body).is_err() {
                return none();
            }
            let mut r = answer(StatusCode::PARTIAL_CONTENT, mime, body, true);
            r.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
            if let Ok(v) = header::HeaderValue::from_str(&format!("bytes {from}-{to}/{len}")) {
                r.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            r
        }
        None if f.read_to_end(&mut body).is_ok() => {
            let mut r = answer(StatusCode::OK, mime, body, true);
            r.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
            r
        }
        None => none(),
    }
}

impl Media {
    pub fn new(dir: PathBuf) -> Media {
        let _ = std::fs::remove_dir_all(&dir);
        let mut seed = [0u8; 12];
        let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut seed);
        let tasks: Arc<(Mutex<Vec<Task>>, Condvar)> = Arc::default();
        for _ in 0..WORKERS {
            let t = tasks.clone();
            let _ = std::thread::Builder::new().name("MediaCompressor-pictures".into()).spawn(move || loop {
                let mut list = lock(&t.0);
                // the newest first: what is on screen now matters more than what was scrolled past
                let task = loop {
                    if let Some(task) = list.pop() {
                        break task;
                    }
                    list = t.1.wait(list).unwrap_or_else(|e| e.into_inner());
                };
                drop(list);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
            });
        }
        Media {
            secret: seed.iter().map(|b| format!("{b:02x}")).collect(),
            dir,
            next: AtomicU64::new(1),
            sides: Mutex::default(),
            small: Mutex::default(),
            blank: Mutex::default(),
            tasks,
            job: Mutex::default(),
        }
    }

    /// Where the page finds everything of this run.
    pub fn base(&self) -> String {
        format!("http://{SCHEME}.localhost/{}", self.secret)
    }

    /// Offers one side of a comparison; its address.
    pub fn offer(&self, side: Side) -> String {
        let id = format!("{}", self.next.fetch_add(1, Ordering::Relaxed));
        let mut s = lock(&self.sides);
        s.push_back((id.clone(), side));
        while s.len() > SIDES_KEPT {
            if let Some((_, side)) = s.pop_front() {
                self.forget(&side);
            }
        }
        let films: Vec<usize> = (0..s.len()).rev().filter(|n| self.is_piece(&s[*n].1)).skip(FILMS_KEPT).collect();
        for n in films {
            if let Some((_, side)) = s.remove(n) {
                self.forget(&side);
            }
        }
        drop(s);
        format!("{}/side/{id}", self.base())
    }

    /// A film's piece that was made for a comparison (not somebody's own file).
    fn is_piece(&self, side: &Side) -> bool {
        matches!(side, Side::File(p, _) if p.starts_with(&self.dir))
    }

    fn forget(&self, side: &Side) {
        if let Side::File(p, _) = side
            && self.is_piece(side) {
                let _ = std::fs::remove_file(p);
                // (its folder goes with the last file in it)
                let _ = p.parent().map(std::fs::remove_dir);
            }
    }

    /// The comparison was closed: nothing is made any more and the pieces of films go.
    pub fn close(&self) {
        lock(&self.job).stop();
        let gone: Vec<Side> = std::mem::take(&mut *lock(&self.sides)).into_iter().map(|(_, side)| side).collect();
        gone.iter().for_each(|side| self.forget(side));
    }

    /// The control of a new comparison; the one before it is ended.
    pub fn new_job(&self) -> Control {
        let c = Control::new();
        std::mem::replace(&mut *lock(&self.job), c.clone()).stop();
        c
    }

    /// A folder for a film's two sides.
    pub fn film_dir(&self) -> PathBuf {
        self.dir.join(format!("p{}", self.next.fetch_add(1, Ordering::Relaxed)))
    }

    fn small(&self, state: &AppState, id: u64) -> Option<Arc<(Vec<u8>, &'static str)>> {
        let item = state.engine()?.item(id)?;
        let key = format!("{}|{}", mc_core::names::key(&item.path), item.bytes);
        if let Some(t) = lock(&self.small).0.get(&key) {
            return Some(t.clone());
        }
        if lock(&self.blank).contains(&key) {
            return None;
        }
        let made = shell_picture(&item.path, SMALL).and_then(|(w, h, px)| mc_image::show::small_bgra(w, h, &px).ok()).or_else(|| match item.kind {
            _ if mc_engine::files::is_offline(&item.path) => None,
            Kind::Image => mc_image::show::small(&std::fs::read(&item.path).ok()?, SMALL).ok(),
            Kind::Video => {
                let at = item.info.as_ref().map_or(0.0, |i| mc_video::preview::first_look(i.seconds));
                Some((state.engine()?.frame(id, at, SMALL, &Control::new()).ok()?, "image/jpeg"))
            }
            Kind::Audio => None,
        });
        let Some(made) = made else {
            // (a film before ffmpeg was found is asked for again)
            if item.kind != Kind::Video || item.info.is_some() {
                lock(&self.blank).insert(key);
            }
            return None;
        };
        let made = Arc::new(made);
        let mut s = lock(&self.small);
        s.0.insert(key.clone(), made.clone());
        s.1.push_back(key);
        while s.1.len() > SMALL_KEPT {
            if let Some(k) = s.1.pop_front() {
                s.0.remove(&k);
            }
        }
        Some(made)
    }

    fn reply(&self, state: &AppState, path: &str, asked: Option<&str>) -> Response<Vec<u8>> {
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        match parts[..] {
            [secret, ..] if secret != self.secret => none(),
            [_, "small", id] => match id.parse().ok().and_then(|id| self.small(state, id)) {
                Some(t) => answer(StatusCode::OK, t.1, t.0.clone(), true),
                None => none(),
            },
            // frame/<file>/<milliseconds>/<edge>
            [_, "frame", id, ms, edge] => {
                let (Ok(id), Ok(ms), Ok(edge)) = (id.parse(), ms.parse::<u64>(), edge.parse::<u32>()) else { return none() };
                match state.engine().and_then(|e| e.frame(id, ms as f64 / 1000.0, edge.clamp(48, 1920), &Control::new()).ok()) {
                    Some(f) => answer(StatusCode::OK, "image/jpeg", f, true),
                    None => none(),
                }
            }
            [_, "side", id] => {
                let side = lock(&self.sides).iter().find(|(i, _)| i == id).map(|(_, s)| s.clone());
                side.map_or_else(none, |s| serve(s, asked))
            }
            _ => none(),
        }
    }
}

/// The scheme's handler: answers from a few threads of its own, so that a slow file never holds the window up.
pub fn handle(state: Arc<AppState>, request: &Request<Vec<u8>>, reply: Reply) {
    let path = request.uri().path().to_string();
    let asked = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(String::from);
    let s = state.clone();
    let task: Task = Box::new(move || reply(s.media.reply(&s, &path, asked.as_deref())));
    let (list, more) = &*state.media.tasks;
    lock(list).push(task);
    more.notify_one();
}

/// The picture Explorer shows for a file (from its cache, when it has one): width, height, BGRA.
fn shell_picture(path: &Path, edge: u32) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY};
    use windows::core::HSTRING;
    // SAFETY: COM stays on for these few threads; every handle is freed below.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let bmp = item.GetImage(SIZE { cx: edge as i32, cy: edge as i32 }, SIIGBF_THUMBNAILONLY).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast()));
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        let mut px = vec![0u8; (w * h * 4).max(0) as usize];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let lines = if w > 0 && h > 0 { GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) } else { 0 };
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bmp.into());
        (lines == h && w > 0).then_some((w as u32, h as u32, px))
    }
}

/// Waits until nothing is being shown any more (the end of the app).
pub fn end(m: &Media) {
    lock(&m.job).stop();
    std::thread::sleep(Duration::from_millis(50));
    let _ = std::fs::remove_dir_all(&m.dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_of_films_do_not_pile_up() {
        let base = std::env::temp_dir().join(format!("mc-media-films-{}", std::process::id()));
        let own = base.join("own.mp4");
        let m = Media::new(base.join("preview"));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&own, b"mine").unwrap();
        m.offer(Side::File(own.clone(), "video/mp4"));
        let mut made = vec![];
        for _ in 0..5 {
            let dir = m.film_dir();
            std::fs::create_dir_all(&dir).unwrap();
            for name in ["before.mp4", "after.mp4"] {
                std::fs::write(dir.join(name), b"piece").unwrap();
                m.offer(Side::File(dir.join(name), "video/mp4"));
            }
            made.push(dir);
        }
        let left: Vec<bool> = made.iter().map(|d| d.exists()).collect();
        assert_eq!(left, [false, false, false, true, true], "the last two comparisons are kept");
        m.close();
        assert!(made.iter().all(|d| !d.exists()));
        assert!(own.exists(), "the user's file stays");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn parts_of_a_film() {
        assert_eq!(range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(range("bytes=100-", 100), None);
        assert_eq!(range("items=1-2", 100), None);
        assert_eq!(range("bytes=0-", PART * 3), Some((0, PART - 1)));
        assert_eq!(range("bytes=5-2", 100), Some((5, 5)), "never backwards");
    }

    #[test]
    fn a_side_is_found_by_its_address_only() {
        let dir = std::env::temp_dir().join(format!("mc-media-side-{}", std::process::id()));
        let m = Media::new(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let film = dir.join("a.mp4");
        std::fs::write(&film, b"0123456789").unwrap();
        let url = m.offer(Side::File(film.clone(), "video/mp4"));
        assert!(url.starts_with(&m.base()) && m.base().len() > 40);
        let r = serve(Side::File(film.clone(), "video/mp4"), Some("bytes=2-4"));
        assert_eq!((r.status().as_u16(), r.body().as_slice()), (206, b"234".as_slice()));
        assert_eq!(r.headers()[header::CONTENT_RANGE], "bytes 2-4/10");
        for _ in 0..SIDES_KEPT {
            m.offer(Side::Bytes(Arc::new(vec![1]), "image/jpeg"));
        }
        assert!(!film.exists(), "old films are cleared away");
        end(&m);
        assert!(!dir.exists());
    }
}
