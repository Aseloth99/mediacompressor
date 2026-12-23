//! Pictures for the window: it shows JPEG, PNG, WebP, AVIF, GIF and BMP itself, everything else is turned into one of them.
use crate::enc::{self, Effort, Format, Quality};
use crate::picture::{Picture, format_name, open};
use crate::{Error, Result};

/// The type of a file the window shows as it is.
pub fn plain_mime(file: &[u8]) -> Option<&'static str> {
    Some(match format_name(file)? {
        "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => return None,
    })
}

fn written(p: &Picture, q: u8) -> Result<(Vec<u8>, &'static str)> {
    if p.transparent() {
        return Ok((enc::encode(p, Format::Webp, Quality { q, full_colour: false }, Effort::Trial)?, "image/webp"));
    }
    Ok((enc::encode(p, Format::Jpeg, Quality { q, full_colour: q > 90 }, Effort::Trial)?, "image/jpeg"))
}

/// The picture so that the window can show it, with nothing visible lost.
pub fn shown(file: &[u8]) -> Result<(Vec<u8>, &'static str)> {
    written(&open(file)?.picture, 97)
}

/// A small picture for the list.
pub fn small(file: &[u8], edge: u32) -> Result<(Vec<u8>, &'static str)> {
    written(&open(file)?.picture.fit(Some(edge))?, 82)
}

/// The same from Windows' own thumbnail (BGRA, colours already multiplied with the transparency).
pub fn small_bgra(w: u32, h: u32, bgra: &[u8]) -> Result<(Vec<u8>, &'static str)> {
    if bgra.len() != w as usize * h as usize * 4 || bgra.is_empty() {
        return Err(Error::Unreadable("wrong size".into()));
    }
    // many thumbnails leave the fourth byte at 0: then there is no transparency at all
    let opaque = bgra.chunks_exact(4).all(|p| p[3] == 0) || bgra.chunks_exact(4).all(|p| p[3] == 255);
    let px = if opaque {
        bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect()
    } else {
        let un = |v: u8, a: u8| if a == 0 { 0 } else { (v as u32 * 255 / a as u32).min(255) as u8 };
        bgra.chunks_exact(4).flat_map(|p| [un(p[2], p[3]), un(p[1], p[3]), un(p[0], p[3]), p[3]]).collect()
    };
    written(&Picture { w, h, channels: if opaque { 3 } else { 4 }, px }, 82)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_window_cannot_show_is_turned_into_jpeg() {
        let p = crate::picture::tests::photo(300, 200);
        let jxl = enc::encode(&p, Format::Jxl, Quality { q: 90, full_colour: true }, Effort::Trial).unwrap();
        assert_eq!(plain_mime(&jxl), None);
        let (f, mime) = shown(&jxl).unwrap();
        assert_eq!((plain_mime(&f), mime), (Some("image/jpeg"), "image/jpeg"));
        let (f, _) = small(&jxl, 96).unwrap();
        assert_eq!(crate::dimensions(&f), Some((96, 64)));
    }

    #[test]
    fn thumbnails_of_windows() {
        let red = [0u8, 0, 200, 0].repeat(16);
        let (f, mime) = small_bgra(4, 4, &red).unwrap();
        let px = open(&f).unwrap().picture;
        assert!(mime == "image/jpeg" && px.px[0] > 180 && px.px[2] < 30);
        let glass = [[0u8, 0, 100, 128].repeat(8), [0u8, 0, 0, 0].repeat(8)].concat();
        assert_eq!(small_bgra(4, 4, &glass).unwrap().1, "image/webp");
        assert!(small_bgra(4, 4, &red[..8]).is_err());
    }
}
