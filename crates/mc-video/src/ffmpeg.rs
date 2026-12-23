//! Finding ffmpeg, and fetching it when the computer has none.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::probe::Tools;
use crate::proc::Control;

const URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
/// Bigger is not ffmpeg.
const MOST: u64 = 500_000_000;

fn pair(dir: &Path) -> Option<Tools> {
    let t = Tools { ffmpeg: dir.join("ffmpeg.exe"), ffprobe: dir.join("ffprobe.exe") };
    (t.ffmpeg.is_file() && t.ffprobe.is_file()).then_some(t)
}

/// PATH first (full paths only: nothing is started from the folder somebody happens to be in), then our own download,
/// 1.x's old folder, and next to the program.
pub fn find(data: &Path, old_data: &Path, exe_dir: Option<&Path>) -> Option<Tools> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = std::env::split_paths(&path).filter(|p| p.is_absolute());
    let own = [data.join("ffmpeg/bin"), data.join("ffmpeg"), old_data.join("ffmpeg/bin")];
    let beside = exe_dir.into_iter().flat_map(|d| [d.to_path_buf(), d.join("ffmpeg/bin"), d.join("ffmpeg")]);
    on_path.chain(own).chain(beside).find_map(|d| pair(&d))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    Stopped,
    /// No connection, or it broke off.
    Network(String),
    /// What came is not what the maker published.
    Damaged(String),
    Disk(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

fn disk(e: impl std::fmt::Display) -> Trouble {
    Trouble::Disk(e.to_string())
}

fn network(e: impl std::fmt::Display) -> Trouble {
    Trouble::Network(e.to_string())
}

fn first_sum(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric()).find(|w| w.len() == 64 && w.chars().all(|c| c.is_ascii_hexdigit())).map(str::to_lowercase)
}

struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Downloads it into `<data>\ffmpeg\bin`: checked against the maker's sum before anything is unpacked.
pub fn download(data: &Path, control: &Control, tell: &mut dyn FnMut(f64)) -> Result<Tools, Trouble> {
    let dir = data.join("ffmpeg");
    std::fs::create_dir_all(&dir).map_err(disk)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("MediaCompressor")
        .build()
        .into();
    let sum = agent.get(format!("{URL}.sha256")).call().map_err(network)?.body_mut().with_config().limit(4096).read_to_string().map_err(network)?;
    let sum = first_sum(&sum).ok_or_else(|| Trouble::Network("no checksum".into()))?;

    let zip = Gone(dir.join(format!("ffmpeg-{}.zip.part", std::process::id())));
    let mut r = agent.get(URL).call().map_err(network)?;
    let total = r.body().content_length();
    let mut body = r.body_mut().with_config().limit(MOST).reader();
    let mut file = std::fs::File::create(&zip.0).map_err(disk)?;
    let (mut hash, mut got, mut buf) = (Sha256::new(), 0u64, vec![0u8; 256 * 1024]);
    loop {
        if !control.go_on() {
            return Err(Trouble::Stopped);
        }
        let n = body.read(&mut buf).map_err(network)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(disk)?;
        got += n as u64;
        if let Some(t) = total.filter(|t| *t > 0) {
            tell((got as f64 / t as f64).min(1.0) * 0.95);
        }
    }
    file.sync_all().map_err(disk)?;
    drop(file);
    if total.is_some_and(|t| t != got) {
        return Err(Trouble::Network(format!("{got} of {} bytes", total.unwrap_or(0))));
    }
    let is: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if is != sum {
        return Err(Trouble::Damaged(format!("sha256 {is} instead of {sum}")));
    }
    let t = unpack(&zip.0, &dir.join("bin"))?;
    tell(1.0);
    Ok(t)
}

/// Takes the two programs out of the archive, wherever they lie in it.
pub fn unpack(zip: &Path, bin: &Path) -> Result<Tools, Trouble> {
    std::fs::create_dir_all(bin).map_err(disk)?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(disk)?).map_err(|e| Trouble::Damaged(e.to_string()))?;
    for want in ["ffmpeg.exe", "ffprobe.exe"] {
        let n = (0..z.len()).find(|n| z.name_for_index(*n).is_some_and(|f| f.rsplit(['/', '\\']).next() == Some(want))).ok_or_else(|| Trouble::Damaged(format!("no {want}")))?;
        let mut from = z.by_index(n).map_err(|e| Trouble::Damaged(e.to_string()))?;
        let new = Gone(bin.join(format!("{want}.new")));
        let mut to = std::fs::File::create(&new.0).map_err(disk)?;
        // reading checks the sum of the entry as well
        std::io::copy(&mut from, &mut to).map_err(disk)?;
        to.sync_all().map_err(disk)?;
        drop(to);
        std::fs::rename(&new.0, bin.join(want)).map_err(disk)?;
    }
    pair(bin).ok_or_else(|| Trouble::Disk("the programs disappeared".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-ff-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_programs_are_taken_out_of_any_folder() {
        let d = dir("zip");
        let zip = d.join("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        for (n, t) in [("ffmpeg-9/doc/ffmpeg.txt", "x"), ("ffmpeg-9/bin/ffmpeg.exe", "bir"), ("ffmpeg-9/bin/ffprobe.exe", "iki"), ("../../evil.exe", "no")] {
            w.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(t.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        let t = unpack(&zip, &d.join("bin")).unwrap();
        assert_eq!(std::fs::read_to_string(&t.ffprobe).unwrap(), "iki");
        assert_eq!(std::fs::read_dir(d.join("bin")).unwrap().count(), 2);
        std::fs::write(&zip, b"not a zip").unwrap();
        assert!(matches!(unpack(&zip, &d.join("bin")), Err(Trouble::Damaged(_))));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn half_a_pair_is_not_taken() {
        let d = dir("find");
        std::fs::create_dir_all(d.join("ffmpeg/bin")).unwrap();
        std::fs::write(d.join("ffmpeg/bin/ffmpeg.exe"), b"x").unwrap();
        assert_eq!(pair(&d.join("ffmpeg/bin")), None);
        std::fs::write(d.join("ffmpeg/bin/ffprobe.exe"), b"x").unwrap();
        assert!(pair(&d.join("ffmpeg/bin")).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_sum_is_read() {
        let s = "A".repeat(64);
        assert_eq!(first_sum(&format!("{s} *ffmpeg.zip\n")), Some("a".repeat(64)));
        assert_eq!(first_sum("<html>not found</html>"), None);
    }
}
