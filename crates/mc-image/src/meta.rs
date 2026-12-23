//! What a file says besides its pixels, and what of it goes into the result.
use imagia::Metadata as Raw;
use imagia::{Exif, Ifd, Tag};
use mc_core::job::Metadata;

/// JPEG keeps EXIF and XMP in segments of at most 64 KB.
const MAX_BLOCK: usize = 65_000;

/// The metadata for the result. `true`: the user should know that all EXIF was dropped, because the location could not be
/// taken out of it alone.
pub fn for_result(src: &Raw, choice: Metadata, tight: bool) -> (Raw, bool) {
    let mut out = Raw { icc: src.icc.clone(), ..Raw::default() };
    if choice == Metadata::StripAll {
        return (out, false);
    }
    let mut lost = false;
    if let Some(raw) = &src.exif {
        let edited = Exif::parse(raw).ok().and_then(|mut e| {
            if e.get(Tag::ORIENTATION).is_some() {
                e.set(Tag::ORIENTATION, 1u16).ok()?; // the pixels are upright now
            }
            if choice == Metadata::StripGps {
                e.remove_ifd(Ifd::Gps).ok()?;
            }
            // the little picture shows the old size and turn
            if tight || raw.len() > MAX_BLOCK || src.orientation.is_some_and(|o| o != imagia::ops::Orientation::Normal) {
                e.remove_thumbnail();
            }
            // only when it must be: this also drops the camera maker's own notes
            if e.as_bytes().len() > MAX_BLOCK {
                e.compact().ok()?;
            }
            Some(e)
        });
        match edited {
            Some(e) if choice == Metadata::StripGps && has_gps(&e) => lost = true,
            Some(e) => out.exif = Some(e.into_bytes()).filter(|b| b.len() <= MAX_BLOCK),
            None if choice == Metadata::StripGps => lost = true,
            // it cannot be read, so it is handed on as it is
            None => out.exif = Some(raw.clone()).filter(|b| b.len() <= MAX_BLOCK),
        }
    }
    if choice == Metadata::Keep {
        // XMP and IPTC may name the place in words: only in "keep"
        out.xmp = src.xmp.clone().filter(|x| x.len() <= MAX_BLOCK && !describes_attachments(x));
        out.iptc = src.iptc.clone().filter(|x| x.len() <= MAX_BLOCK);
        out.comments = src.comments.clone();
    }
    (out, lost)
}

/// Phones write there where the brightness map or the short film behind the photo begins. The result has neither, and a
/// viewer that believes the note shows a broken picture.
fn describes_attachments(xmp: &[u8]) -> bool {
    let has = |s: &[u8]| xmp.windows(s.len()).any(|w| w == s);
    has(b"hdrgm:") || has(b"GContainer") || has(b"Container:Directory") || has(b"MicroVideo") || has(b"MotionPhoto")
}

/// True for a profile that fits pictures with this many channels.
pub fn icc_fits(icc: &[u8], channels: usize) -> bool {
    match icc.get(16..20) {
        Some(b"GRAY") => channels == 1,
        Some(b"RGB ") => channels != 1,
        _ => false,
    }
}

/// Writes it into a finished file; the file as it is when it cannot take it.
pub fn write(file: Vec<u8>, meta: &Raw) -> Vec<u8> {
    let mut m = meta.clone();
    m.comments.clear();
    if m.exif.is_none() && m.icc.is_none() && m.xmp.is_none() && m.iptc.is_none() {
        return file;
    }
    imagia::embed_metadata(&file, &m).unwrap_or(file)
}

/// Takes the forbidden metadata out of a file whose pixels stay as they are. None when that is not possible.
pub fn clean(file: &[u8], choice: Metadata) -> Option<Vec<u8>> {
    use imagia::MetadataKinds as K;
    match choice {
        Metadata::Keep => Some(file.to_vec()),
        Metadata::StripAll => imagia::strip_metadata(file, K::privacy()).ok().map(|b| b.into_owned()),
        Metadata::StripGps => {
            let m = imagia::metadata(file).ok()?;
            let without = imagia::strip_metadata(file, K::XMP | K::IPTC).ok()?;
            let gps = |m: &Raw| m.exif.as_deref().is_some_and(|e| Exif::parse(e).map_or(true, |e| has_gps(&e)));
            if !gps(&m) {
                return Some(without.into_owned());
            }
            let out = imagia::edit_exif(&without, |e| e.remove_ifd(Ifd::Gps).map(|_| ())).ok()?.into_owned();
            // looked at again: a place that is still there must not go out as "removed"
            (!gps(&imagia::metadata(&out).ok()?)).then_some(out)
        }
    }
}

fn has_gps(e: &Exif) -> bool {
    e.entries().iter().any(|x| x.tag.ifd == Ifd::Gps)
}
