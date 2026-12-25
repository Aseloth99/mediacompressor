//! The last step: a finished file gets its dates and its name; an original that is replaced goes to the Recycle Bin.
use std::io;
use std::os::windows::fs::{FileTimesExt, MetadataExt};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};
use windows::core::PCWSTR;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0, 0]).collect()
}

/// The day it was taken stays the file's day: folders and galleries sort by it.
pub fn copy_dates(from: &Path, to: &Path) -> io::Result<()> {
    let m = from.metadata()?;
    let t = std::fs::FileTimes::new().set_modified(m.modified()?).set_created(m.created()?).set_accessed(m.accessed()?);
    std::fs::File::options().write(true).open(to)?.set_times(t)
}

/// Antivirus and indexers hold a fresh file for a moment.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut last = Ok(());
    for wait in [0, 50, 150, 400, 1000] {
        std::thread::sleep(Duration::from_millis(wait));
        last = std::fs::rename(from, to);
        if last.is_ok() {
            break;
        }
    }
    last
}

/// Results that finish in the same moment look for a free name one after the other: a rename writes over what is there.
static NAMING: Mutex<()> = Mutex::new(());

/// The finished file gets this name or, with `free`, the next one that nobody has.
pub fn settle(part: &Path, to: &Path, free: bool) -> io::Result<PathBuf> {
    let _one = NAMING.lock().unwrap_or_else(PoisonError::into_inner);
    let to = if free { mc_core::names::free_name(to) } else { to.to_path_buf() };
    rename(part, &to).map(|()| to)
}

/// Only a fixed disk surely has a Recycle Bin; on a stick or a share "delete" is for good.
pub fn has_recycle_bin(p: &Path) -> bool {
    const DRIVE_FIXED: u32 = 3;
    let Some(root) = p.components().next().and_then(|c| match c {
        std::path::Component::Prefix(p) => Some(format!("{}\\", p.as_os_str().to_string_lossy().trim_start_matches(r"\\?\"))),
        _ => None,
    }) else {
        return false;
    };
    // SAFETY: a path that ends with 0.
    root.len() == 3 && unsafe { GetDriveTypeW(PCWSTR(wide(Path::new(&root)).as_ptr())) } == DRIVE_FIXED
}

/// Moves one file to the Recycle Bin, never past it.
pub fn recycle(p: &Path) -> io::Result<()> {
    if !has_recycle_bin(p) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "no recycle bin"));
    }
    let from = wide(p);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        // a file too big for the bin asks (and is refused, as nothing may be shown) instead of being deleted
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };
    // SAFETY: the list ends with two zeros and lives until the call returns.
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() || p.exists() {
        return Err(io::Error::other(format!("the recycle bin did not take it ({r})")));
    }
    Ok(())
}

/// The new file takes the place of the original, which goes to the Recycle Bin. At no moment is there neither. After an
/// error the original is there, or `part` still is: only the caller that sees the original may delete `part`.
pub fn replace(part: &Path, src: &Path, ext: &str) -> io::Result<PathBuf> {
    let dst = src.with_extension(ext);
    if !dst.as_os_str().eq_ignore_ascii_case(src.as_os_str()) {
        // "a.heic" becomes "a.jpg", and an "a.jpg" of somebody else is there: it is not touched
        let dst = settle(part, &dst, true)?;
        return match recycle(src) {
            Err(e) if src.exists() => {
                let _ = std::fs::remove_file(&dst);
                Err(e)
            }
            _ => Ok(dst),
        };
    }
    // (an original that somebody removed meanwhile is in nobody's way)
    if let Err(e) = recycle(src)
        && src.exists()
    {
        return Err(e);
    }
    // the original is in the bin now, so the new file has to stay under some name: as a copy if something holds it
    settle(part, src, false).or_else(|_| settle(part, src, true)).or_else(|_| {
        let to = mc_core::names::free_name(src);
        std::fs::copy(part, &to)?;
        let _ = copy_dates(part, &to);
        let _ = std::fs::remove_file(part);
        Ok(to)
    })
}

/// A small file of the cloud that is not on this disk yet: opening it downloads it.
pub fn is_offline(p: &Path) -> bool {
    const OFFLINE: u32 = 0x1000 | 0x0040_0000;
    p.metadata().is_ok_and(|m| m.file_attributes() & OFFLINE != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_drives() {
        let d = std::env::temp_dir().join(format!("mc-files-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::write(&a, b"1").unwrap();
        std::fs::write(&b, b"2").unwrap();
        let day = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        std::fs::File::options().write(true).open(&a).unwrap().set_times(std::fs::FileTimes::new().set_modified(day).set_created(day)).unwrap();
        copy_dates(&a, &b).unwrap();
        assert_eq!((b.metadata().unwrap().modified().unwrap(), b.metadata().unwrap().created().unwrap()), (day, day));
        assert!(has_recycle_bin(&std::env::temp_dir()));
        assert!(!has_recycle_bin(Path::new(r"\\server\share\x.jpg")));
        assert!(!has_recycle_bin(Path::new("x.jpg")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn results_that_finish_together_get_names_of_their_own() {
        let d = std::env::temp_dir().join(format!("mc-settle-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let parts: Vec<_> = (0..24).map(|i| d.join(format!("{i}.mcpart.jpg"))).collect();
        parts.iter().enumerate().for_each(|(i, p)| std::fs::write(p, i.to_string()).unwrap());
        std::thread::scope(|s| parts.iter().for_each(|p| drop(s.spawn(|| settle(p, &d.join("foto.jpg"), true).unwrap()))));
        let mut found: Vec<usize> = std::fs::read_dir(&d).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap().parse().unwrap()).collect();
        found.sort_unstable();
        assert_eq!(found, (0..24).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_original_that_the_bin_does_not_take_stays_alone() {
        let d = std::env::temp_dir().join(format!("mc-refused-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (src, part) = (d.join("foto.heic"), d.join("foto.mcpart.jpg"));
        std::fs::write(&src, "eski").unwrap();
        std::fs::write(&part, "yeni").unwrap();
        // held without the right to delete it: the bin refuses it
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::File::options().read(true), 1).open(&src).unwrap();
        assert!(replace(&part, &src, "jpg").is_err());
        drop(held);
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "eski");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no second copy is left");
        // the original was removed by somebody while the new file was made: the new file is all there is
        std::fs::remove_file(&src).unwrap();
        for ext in ["jpg", "heic"] {
            std::fs::write(&part, "yeni").unwrap();
            assert_eq!(std::fs::read_to_string(replace(&part, &src, ext).unwrap()).unwrap(), "yeni");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "leaves small files in this computer's Recycle Bin"]
    fn a_new_file_that_something_holds_is_never_lost() {
        let d = std::env::temp_dir().join(format!("mc-held-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (src, part) = (d.join("foto.jpg"), d.join("foto.mcpart.jpg"));
        std::fs::write(&src, "eski").unwrap();
        std::fs::write(&part, "yeni").unwrap();
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::File::options().read(true), 1).open(&part).unwrap();
        let to = replace(&part, &src, "jpg").unwrap();
        assert_eq!(std::fs::read_to_string(to).unwrap(), "yeni");
        drop(held);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "leaves two small files in this computer's Recycle Bin"]
    fn the_original_goes_to_the_bin_and_strangers_stay() {
        let d = std::env::temp_dir().join(format!("mc-replace-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (n, t) in [("foto.heic", "eski"), ("foto.jpg", "başkası"), ("foto.mcpart.jpg", "yeni")] {
            std::fs::write(d.join(n), t).unwrap();
        }
        let to = replace(&d.join("foto.mcpart.jpg"), &d.join("foto.heic"), "jpg").unwrap();
        assert_eq!(to, d.join("foto (2).jpg"));
        assert_eq!(std::fs::read_to_string(d.join("foto.jpg")).unwrap(), "başkası");
        assert!(!d.join("foto.heic").exists());
        std::fs::write(d.join("x.mcpart.JPG"), "yeni").unwrap();
        assert_eq!(replace(&d.join("x.mcpart.JPG"), &d.join("foto.jpg"), "jpg").unwrap(), d.join("foto.jpg"));
        assert_eq!(std::fs::read_to_string(d.join("foto.jpg")).unwrap(), "yeni");
        let _ = std::fs::remove_dir_all(&d);
    }
}
