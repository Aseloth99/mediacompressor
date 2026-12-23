//! Which files a job takes and what the results are called. Nothing is ever written over another source's result, and
//! the names are the same in every run, so a second run finds what the first one finished.
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use crate::kinds::{self, Filter};

/// Results are written as `name.mcpart.ext` and renamed when they are complete: a half-written file never looks done.
pub const PART: &str = ".mcpart";
/// Folders of earlier results are not taken again.
const RESULT_DIRS: &[&str] = &["compressed", "sıkıştırılmış"];

pub fn part_path(dst: &Path) -> PathBuf {
    let ext = dst.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let stem = dst.file_stem().unwrap_or_default().to_string_lossy();
    dst.with_file_name(format!("{stem}{PART}{ext}"))
}

pub fn is_part(path: &Path) -> bool {
    path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with(PART))
}

/// Removes what an interrupted run left in the output folder; how many files.
pub fn sweep_parts(dir: &Path) -> usize {
    let mut n = 0;
    walk(dir, true, &mut |p| {
        if is_part(p) && std::fs::remove_file(p).is_ok() {
            n += 1;
        }
    }, &|_| false);
    n
}

/// Windows compares names without case.
pub fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn walk(dir: &Path, deep: bool, file: &mut dyn FnMut(&Path), skip: &dyn Fn(&Path) -> bool) {
    // a list instead of recursion: a deep tree must not end the stack; links are not followed (they may go in circles)
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        let mut names: Vec<_> = entries.flatten().collect();
        names.sort_by_key(|e| natural(&e.file_name().to_string_lossy()));
        let mut below = vec![];
        for e in names {
            let Ok(t) = e.file_type() else { continue };
            let p = e.path();
            if t.is_dir() {
                if deep && !skip(&p) {
                    below.push(p);
                }
            } else if t.is_file() || (t.is_symlink() && p.is_file()) {
                file(&p);
            }
        }
        dirs.extend(below.into_iter().rev());
    }
}

/// IMG_2 before IMG_10: digits compare as numbers.
fn natural(name: &str) -> Vec<(bool, u64, String)> {
    let mut parts: Vec<(bool, u64, String)> = vec![];
    let lower = name.to_lowercase();
    let mut chars = lower.chars().peekable();
    while let Some(c) = chars.peek().copied() {
        let digit = c.is_ascii_digit();
        let mut run = String::new();
        while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit() == digit) {
            run.push(*c);
            chars.next();
        }
        parts.push((!digit, run.parse().unwrap_or(0), run));
    }
    parts
}

/// The files of these sources, in the order they were given; folders in natural order. `out` is not searched.
pub fn collect(sources: &[PathBuf], out: Option<&Path>, filter: Filter, deep: bool) -> Vec<PathBuf> {
    let (mut found, mut seen) = (vec![], HashSet::new());
    let out_key = out.map(key);
    let skip = |p: &Path| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        RESULT_DIRS.contains(&name.as_str()) || out_key.as_ref().is_some_and(|o| key(p) == *o)
    };
    let mut take = |p: &Path| {
        if !is_part(p) && kinds::kind_of(p).is_some_and(|k| filter.takes(k)) && seen.insert(key(p)) {
            found.push(p.to_path_buf());
        }
    };
    for s in sources {
        if s.is_dir() {
            walk(s, deep, &mut take, &skip);
        } else if s.is_file() {
            take(s);
        }
    }
    found
}

/// The folder that all sources share: below it their folders are kept in the output.
pub fn common_root(sources: &[PathBuf]) -> Option<PathBuf> {
    let roots = sources.iter().map(|s| if s.is_dir() { s.clone() } else { s.parent().map(Path::to_path_buf).unwrap_or_default() });
    let mut common: Option<Vec<Component>> = None;
    let all: Vec<PathBuf> = roots.collect();
    for r in &all {
        let parts: Vec<Component> = r.components().collect();
        common = Some(match common {
            None => parts,
            Some(c) => c.into_iter().zip(parts).take_while(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str())).map(|(a, _)| a).collect(),
        });
    }
    common.filter(|c| !c.is_empty()).map(|c| c.iter().collect())
}

/// Where the results go.
#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    /// Below this folder, with the sources' own folders under `root`.
    Folder { dir: PathBuf, root: Option<PathBuf> },
    /// Next to the source, with this added to the name (" - küçük").
    Beside { suffix: String },
    /// In the source's place (its extension may change).
    InPlace,
}

impl Where {
    fn base(&self, src: &Path) -> PathBuf {
        match self {
            Where::Folder { dir, root } => {
                let below = root.as_deref().and_then(|r| src.strip_prefix(r).ok()).filter(|p| p.components().all(|c| matches!(c, Component::Normal(_))));
                match below {
                    Some(p) if !p.as_os_str().is_empty() => dir.join(p),
                    _ => dir.join(src.file_name().unwrap_or_default()),
                }
            }
            Where::Beside { suffix } => {
                let stem = src.file_stem().unwrap_or_default().to_string_lossy();
                let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
                src.with_file_name(format!("{stem}{suffix}{ext}"))
            }
            Where::InPlace => src.to_path_buf(),
        }
    }
}

/// The extension a result gets: the first one, or one of the others when the content decides (a PNG without
/// transparency is written as JPEG).
pub type Exts = Vec<String>;

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    // `with_extension` would cut "a.b" of a file without an extension only when it has one: every source here has one
    p.with_extension(ext)
}

/// Hands out the names of one job.
pub struct Names {
    place: Where,
    owner: HashMap<String, usize>,
    taken: HashSet<String>,
    given: HashMap<usize, (Exts, PathBuf)>,
}

impl Names {
    /// `files`: every source in the queue's order with the extensions its result may get.
    pub fn new(place: Where, files: &[(PathBuf, Exts)]) -> Names {
        let mut owner = HashMap::new();
        // a source that keeps its own extension owns its name (turning everything into WebP: a.webp before a.png)
        for own in [true, false] {
            for (i, (src, exts)) in files.iter().enumerate() {
                let same = exts.first().is_some_and(|e| *e == kinds::ext(src));
                if same == own
                    && let Some(e) = exts.first() {
                        owner.entry(key(&with_ext(&place.base(src), e))).or_insert(i);
                    }
            }
        }
        Names { place, owner, taken: HashSet::new(), given: HashMap::new() }
    }

    /// The path for source `i` (with its first extension); the names it may use are kept for it. Asked again with the
    /// same extensions it gives the same answer.
    pub fn claim(&mut self, i: usize, src: &Path, exts: &Exts) -> PathBuf {
        if let Some((e, p)) = self.given.get(&i) {
            if e == exts {
                return p.clone();
            }
            let old: Vec<String> = e.iter().map(|x| key(&with_ext(p, x))).collect();
            for k in old {
                self.taken.remove(&k);
            }
        }
        let first = exts.first().cloned().unwrap_or_else(|| kinds::ext(src));
        let base = with_ext(&self.place.base(src), &first);
        let free = |p: &Path| exts.iter().all(|e| {
            let k = key(&with_ext(p, e));
            !self.taken.contains(&k) && self.owner.get(&k).is_none_or(|o| *o == i)
        });
        let mut path = base.clone();
        if !free(&path) {
            let stem = base.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let own = kinds::ext(src);
            // the other file had another extension: say which one this came from; the same name twice: count
            let converted = !own.is_empty() && !(own == first && self.has_rival(i, &base));
            let named = if converted { format!("{stem} ({own})") } else { stem };
            path = base.with_file_name(format!("{named}.{first}"));
            let mut n = 2;
            while !free(&path) {
                path = base.with_file_name(format!("{named} ({n}).{first}"));
                n += 1;
            }
        }
        for e in exts {
            self.taken.insert(key(&with_ext(&path, e)));
        }
        self.given.insert(i, (exts.clone(), path.clone()));
        path
    }

    /// Another source has exactly this name: two files of one name and extension from different folders ("x (jpg).jpg"
    /// would say nothing, they are counted).
    fn has_rival(&self, i: usize, base: &Path) -> bool {
        let k = key(base);
        self.owner.get(&k).is_some_and(|o| *o != i) || self.given.iter().any(|(n, (e, p))| *n != i && e.iter().any(|x| key(&with_ext(p, x)) == k))
    }
}

/// A complete result that is already there. Files of 0 bytes were left by old versions.
pub fn existing(path: &Path, exts: &Exts) -> Option<PathBuf> {
    exts.iter().map(|e| with_ext(path, e)).find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// A name next to `path` that is free ("x (2).jpg").
pub fn free_name(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| path.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-core-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    fn e(list: &[&str]) -> Exts {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn collects_in_natural_order_without_results_and_parts() {
        let d = dir("collect");
        for f in ["IMG_10.jpg", "IMG_2.JPG", "a.mcpart.jpg", "not.txt", "alt/v.mp4", "Sıkıştırılmış/eski.jpg", "out/y.jpg"] {
            put(&d.join(f));
        }
        let names = |v: Vec<PathBuf>| v.iter().map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect::<Vec<_>>();
        let out = d.join("out");
        assert_eq!(names(collect(&[d.clone()], Some(&out), Filter::All, true)), ["IMG_2.JPG", "IMG_10.jpg", "alt/v.mp4"]);
        assert_eq!(names(collect(&[d.clone()], Some(&out), Filter::Images, false)), ["IMG_2.JPG", "IMG_10.jpg"]);
        assert_eq!(names(collect(&[d.join("alt/v.mp4"), d.clone()], Some(&out), Filter::All, true)), ["alt/v.mp4", "IMG_2.JPG", "IMG_10.jpg"], "once, in the given order");
        assert_eq!(sweep_parts(&d), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn folders_are_kept_below_the_common_one() {
        let root = common_root(&[PathBuf::from(r"C:\foto\yaz"), PathBuf::from(r"c:\foto\kış")]).unwrap();
        assert_eq!(root, PathBuf::from(r"C:\foto"));
        assert_eq!(common_root(&[PathBuf::from(r"C:\a"), PathBuf::from(r"D:\b")]), None);
        let w = Where::Folder { dir: r"D:\out".into(), root: Some(r"C:\foto".into()) };
        assert_eq!(w.base(Path::new(r"C:\foto\yaz\1.jpg")), PathBuf::from(r"D:\out\yaz\1.jpg"));
        assert_eq!(w.base(Path::new(r"E:\x\2.jpg")), PathBuf::from(r"D:\out\2.jpg"));
        assert_eq!(Where::Beside { suffix: " - küçük".into() }.base(Path::new(r"C:\a\f.mp4")), PathBuf::from(r"C:\a\f - küçük.mp4"));
    }

    #[test]
    fn two_sources_never_share_a_result() {
        let place = Where::Folder { dir: r"C:\o".into(), root: None };
        let files: Vec<(PathBuf, Exts)> = vec![
            (r"C:\1\a.png".into(), e(&["png", "jpg"])),
            (r"C:\1\a.jpg".into(), e(&["jpg"])),
            (r"C:\2\a.jpg".into(), e(&["jpg"])),
            (r"C:\1\f.avi".into(), e(&["mp4"])),
            (r"C:\1\f.mp4".into(), e(&["mp4"])),
        ];
        let run = || {
            let mut n = Names::new(place.clone(), &files);
            files.iter().enumerate().map(|(i, (p, x))| n.claim(i, p, x).file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(run(), ["a (png).png", "a.jpg", "a (2).jpg", "f (avi).mp4", "f.mp4"]);
        assert_eq!(run(), run(), "the same in every run");
    }

    #[test]
    fn a_format_for_all_and_a_late_change() {
        let place = Where::Folder { dir: r"C:\o".into(), root: None };
        let files: Vec<(PathBuf, Exts)> =
            vec![(r"C:\1\a.png".into(), e(&["webp"])), (r"C:\1\a.webp".into(), e(&["webp"])), (r"C:\1\a.jpg".into(), e(&["webp"]))];
        let mut n = Names::new(place, &files);
        let name = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name(n.claim(0, &files[0].0, &files[0].1)), "a (png).webp");
        assert_eq!(name(n.claim(2, &files[2].0, &files[2].1)), "a (jpg).webp");
        assert_eq!(name(n.claim(1, &files[1].0, &files[1].1)), "a.webp");
        // the user gave the file another format before it started
        assert_eq!(name(n.claim(2, &files[2].0, &e(&["avif"]))), "a.avif");
        assert_eq!(name(n.claim(2, &files[2].0, &e(&["avif"]))), "a.avif");
    }

    #[test]
    fn part_names() {
        let p = part_path(Path::new(r"C:\o\film.mp4"));
        assert_eq!(p, PathBuf::from(r"C:\o\film.mcpart.mp4"));
        assert!(is_part(&p) && !is_part(Path::new("film.tmp.mp4")));
    }

    #[test]
    fn existing_results_and_free_names() {
        let d = dir("exist");
        put(&d.join("a.jpg"));
        std::fs::write(d.join("b.jpg"), b"").unwrap();
        assert_eq!(existing(&d.join("a.png"), &e(&["png", "jpg"])), Some(d.join("a.jpg")));
        assert_eq!(existing(&d.join("b.jpg"), &e(&["jpg"])), None);
        assert_eq!(free_name(&d.join("a.jpg")), d.join("a (2).jpg"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
