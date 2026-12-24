//! Explorer (off until the user turns it on in Settings). On the right click of a photo, a film, a sound or a folder:
//! "MediaSlim" with "Listeye Ekle", "Hemen Sıkıştır" and one entry for each place files are sent to (WhatsApp,
//! e-mail, Discord). In the Send To menu: the shortcut of 1.x, which hands over every selected item at once.
//!
//! Explorer starts one program for every selected file, all at the same moment. Each of them leaves its paths in a small
//! file in the inbox and ends; the running copy (or the first of them) collects what lies there (`take`).
use std::path::{Path, PathBuf};
use std::time::Duration;

use mc_core::config;
use mc_core::kinds::{AUDIO_EXTS, IMAGE_EXTS, VIDEO_EXTS};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::UI::Shell::{FOLDERID_SendTo, KF_FLAG_DEFAULT, SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHGetKnownFolderPath};
use windows::core::{HSTRING, PCWSTR};

use crate::lang::t;

/// The paths go to the list.
pub const ADD: &str = "--add";
/// They are compressed at once, next to the originals.
pub const NOW: &str = "--now";
/// With the settings of a preset.
pub const PRESET: &str = "--preset";

/// Name of our key below `shell`, and the names the shortcut has or had (before 2.1 it followed the language).
const VERB: &str = "MediaCompressor";
const LINKS: [&str; 4] = [crate::NAME, "Medya Sıkıştırıcı", "Media Compressor", "MediaCompressor"];

fn classes() -> impl Iterator<Item = String> {
    let files = [IMAGE_EXTS, VIDEO_EXTS, AUDIO_EXTS].into_iter().flatten().map(|e| format!(r"SystemFileAssociations\.{e}"));
    files.chain(["Directory".to_string()])
}

fn key(class: &str) -> String {
    format!(r"Software\Classes\{class}\shell\{VERB}")
}

/// The entries of the menu: name of the key (Explorer sorts by it), text, arguments.
fn entries() -> [(&'static str, &'static str, String); 5] {
    [
        ("1add", t("Listeye Ekle", "Add to the List"), ADD.into()),
        ("2now", t("Hemen Sıkıştır", "Compress Now"), NOW.into()),
        ("3whatsapp", t("WhatsApp İçin Küçült", "Shrink for WhatsApp"), format!("{NOW} {PRESET} whatsapp")),
        ("4email", t("E-posta İçin Küçült", "Shrink for E-mail"), format!("{NOW} {PRESET} email")),
        ("5discord", t("Discord İçin Küçült", "Shrink for Discord"), format!("{NOW} {PRESET} discord")),
    ]
}

fn command(exe: &Path, arguments: &str) -> String {
    format!("\"{}\" {arguments} \"%1\"", exe.display())
}

fn read(key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buffer = [0u16; 2048];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: the buffer and its size belong together; the call writes a terminated string.
    let code = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
    (code == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(0)]))
}

fn write(key: &str, name: &str, value: &str) -> bool {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: the terminated string lives through the call; the key is made when it is missing.
    let code = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32) };
    code == ERROR_SUCCESS
}

fn send_to() -> Option<PathBuf> {
    // SAFETY: plain query; the string is freed after copying.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_SendTo, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn links() -> Vec<PathBuf> {
    send_to().into_iter().flat_map(|d| LINKS.map(|n| d.join(format!("{n}.lnk")))).collect()
}

fn in_menu() -> bool {
    read(&key("Directory"), "MUIVerb").is_some()
}

pub fn is_enabled() -> bool {
    in_menu() || links().iter().any(|l| l.is_file())
}

fn write_menu(exe: &Path) -> bool {
    let icon = format!("{},0", exe.display());
    classes().all(|c| {
        let k = key(&c);
        // (more than 15 files: Explorer hides the entry; Send To takes any number)
        [("MUIVerb", crate::NAME), ("Icon", icon.as_str()), ("MultiSelectModel", "Document"), ("SubCommands", "")].iter().all(|(n, v)| write(&k, n, v))
            && entries().iter().all(|(name, text, arguments)| {
                let e = format!(r"{k}\shell\{name}");
                write(&e, "MUIVerb", text) && write(&e, "MultiSelectModel", "Document") && write(&format!(r"{e}\command"), "", &command(exe, arguments))
            })
    })
}

fn write_link(exe: &Path) {
    let Some(dir) = send_to() else { return };
    let link = dir.join(format!("{}.lnk", crate::NAME));
    links().iter().filter(|l| **l != link).for_each(|l| drop(std::fs::remove_file(l)));
    if let Err(e) = crate::tektik::make_link(&link, exe, ADD) {
        log::warn!("Send To: {e}");
    }
}

fn told() {
    // SAFETY: a plain message: Explorer reads the entries again.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Takes everything away, whatever wrote it.
pub fn disable() -> bool {
    for c in classes() {
        // SAFETY: only our own key and what is under it.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(HSTRING::from(key(&c)).as_ptr())) };
    }
    links().iter().for_each(|l| drop(std::fs::remove_file(l)));
    told();
    !is_enabled()
}

pub fn set(on: bool) -> Result<bool, String> {
    if !crate::autostart::writes_allowed() {
        return Err("shell_menu_failed".into());
    }
    let exe = std::env::current_exe().map_err(|_| "shell_menu_failed")?;
    let done = if on {
        write_link(&exe);
        let done = write_menu(&exe);
        told();
        if !done {
            disable();
        }
        done
    } else {
        disable()
    };
    if done { Ok(on) } else { Err("shell_menu_failed".into()) }
}

/// The program was moved, or the language changed: what is there is written again; nothing new is added.
pub fn refresh() {
    let Ok(exe) = std::env::current_exe() else { return };
    if !crate::autostart::writes_allowed() {
        return;
    }
    let (first, text, arguments) = &entries()[0];
    let name = read(&key("Directory"), "MUIVerb");
    let e = format!(r"{}\shell\{first}", key("Directory"));
    if name.is_some() && (name.as_deref() != Some(crate::NAME) || read(&format!(r"{e}\command"), "") != Some(command(&exe, arguments)) || read(&e, "MUIVerb").as_deref() != Some(text)) {
        write_menu(&exe);
        told();
    }
    let link = send_to().map(|d| d.join(format!("{}.lnk", crate::NAME)));
    if links().iter().any(|l| l.is_file()) && !link.is_some_and(|l| crate::tektik::link_is(&l, &exe)) {
        write_link(&exe);
    }
}

/// The installed copy in this folder is being removed: its entries go with it, another copy's stay.
pub fn leave(dir: &Path) {
    let menu = read(&format!(r"{}\shell\{}\command", key("Directory"), entries()[0].0), "");
    let link = links().into_iter().find(|l| l.is_file()).map(|l| crate::tektik::win::shortcut_target(&l));
    if menu.or(link).is_some_and(|c| crate::tektik::lies_in(&c, dir)) {
        disable();
    }
}

// ------------------------------------------------------------------ what Explorer hands over

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Given {
    pub paths: Vec<PathBuf>,
    pub now: bool,
    /// "" = the current settings.
    pub preset: String,
}

/// The files of a command line. 1.x's shortcut gives them without a flag: every full path that exists counts.
pub fn given(args: &[String], cwd: &str) -> Option<Given> {
    let mut g = Given::default();
    let mut rest = args.iter().skip(1);
    let mut flagged = false;
    while let Some(a) = rest.next() {
        match a.as_str() {
            ADD => flagged = true,
            NOW => (flagged, g.now) = (true, true),
            PRESET => g.preset = rest.next().cloned().unwrap_or_default(),
            "--wait-pid" | "--updated" => drop(rest.next()),
            _ if a.is_empty() || a.starts_with("--") => {}
            _ => {
                let p = Path::new(cwd).join(a.trim_matches('"'));
                if (flagged || Path::new(a).is_absolute()) && p.exists() && !g.paths.contains(&p) {
                    g.paths.push(p);
                }
            }
        }
    }
    (!g.paths.is_empty()).then_some(g)
}

fn inbox() -> PathBuf {
    config::data_dir().join("inbox")
}

/// Leaves the files for the copy that runs.
pub fn put(g: &Given) {
    let mut text = format!("{}\n{}\n", if g.now { NOW } else { ADD }, g.preset);
    text.extend(g.paths.iter().map(|p| format!("{}\n", p.display())));
    let _ = std::fs::create_dir_all(inbox());
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let _ = config::atomic_write(&inbox().join(format!("{nanos:020}-{}.txt", std::process::id())), text.as_bytes());
}

fn parse(text: &str) -> Option<Given> {
    let mut lines = text.lines();
    let (mode, preset) = (lines.next()?, lines.next()?);
    let paths: Vec<PathBuf> = lines.filter(|l| !l.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute()).collect();
    (!paths.is_empty()).then(|| Given { paths, now: mode == NOW, preset: preset.into() })
}

/// Files that wait, those with the same wish together.
pub fn take() -> Vec<Given> {
    let Ok(dir) = std::fs::read_dir(inbox()) else { return vec![] };
    let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    files.sort();
    let mut all: Vec<Given> = vec![];
    for f in files {
        let text = std::fs::read_to_string(&f);
        // one that cannot be removed would come again and again
        if std::fs::remove_file(&f).is_err() {
            continue;
        }
        let Some(g) = text.ok().and_then(|t| parse(&t)) else { continue };
        match all.iter_mut().find(|a| a.now == g.now && a.preset == g.preset) {
            Some(a) => a.paths.extend(g.paths),
            None => all.push(g),
        }
    }
    all
}

/// The other files of the same click follow within this time.
pub const GATHER: Duration = Duration::from_millis(500);

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn files_of_a_command_line() {
        let d = std::env::temp_dir().join(format!("mc-given-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a b.jpg"), d.join("c.mp4"));
        std::fs::write(&a, b"1").unwrap();
        std::fs::write(&b, b"1").unwrap();
        let (pa, pb, cwd) = (a.display().to_string(), b.display().to_string(), d.display().to_string());
        assert_eq!(given(&args(&["x.exe", "--minimized"]), &cwd), None);
        assert_eq!(given(&args(&["x.exe", &pa, &pb]), "C:\\").unwrap().paths, [a.clone(), b.clone()], "1.x's shortcut");
        assert_eq!(given(&args(&["x.exe", "c.mp4"]), &cwd), None, "only full paths without a flag");
        let g = given(&args(&["x.exe", "--now", "--preset", "discord", "c.mp4", "yok.jpg"]), &cwd).unwrap();
        assert_eq!(g, Given { paths: vec![b.clone()], now: true, preset: "discord".into() });
        assert_eq!(given(&args(&["x.exe", "--updated", &pa, "--add", &pb]), &cwd).unwrap().paths, [b]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_letter_in_the_inbox() {
        let g = Given { paths: vec![r"C:\a\ş b.jpg".into(), r"D:\x".into()], now: true, preset: "email".into() };
        assert_eq!(parse(&format!("{NOW}\nemail\n{}\n{}\n", g.paths[0].display(), g.paths[1].display())), Some(g));
        assert_eq!(parse("--add\n\nfoto.jpg\n"), None, "a path without a drive is nobody's");
        assert_eq!(parse(""), None);
    }

    #[test]
    fn the_entries_quote_the_program_and_the_file() {
        let c = command(Path::new(r"C:\Program Files\M\MediaCompressor.exe"), &entries()[4].2);
        assert_eq!(c, r#""C:\Program Files\M\MediaCompressor.exe" --now --preset discord "%1""#);
        assert!(classes().any(|c| c == r"SystemFileAssociations\.heic") && classes().last().unwrap() == "Directory");
        for (_, _, a) in entries() {
            if let Some((_, p)) = a.split_once("--preset ") {
                assert!(mc_core::profiles::values(p).is_some(), "{p}");
            }
        }
    }
}
