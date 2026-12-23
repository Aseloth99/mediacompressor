use super::*;
use crate::picture::tests::{photo, screen};

fn opts(format: ImageFormat) -> Options {
    Options { format, edge: None, wish: Wish::Look(Level::Balanced), metadata: Metadata::Keep, target: None, hint: None }
}

fn never() -> bool {
    false
}

fn jpeg(p: &Picture, q: u8) -> Vec<u8> {
    enc::encode(p, Format::Jpeg, Quality { q, full_colour: false }, Effort::Final).unwrap()
}

fn score(a: &Picture, file: &[u8]) -> f64 {
    smart::Judge::new(a).unwrap().score_file(file).unwrap()
}

#[test]
fn every_format_is_written_and_read_again() {
    let p = photo(480, 320);
    let file = enc::png_lossless(&p, Effort::Trial).unwrap();
    for f in [ImageFormat::Jpeg, ImageFormat::Webp, ImageFormat::Avif, ImageFormat::Jxl, ImageFormat::Png] {
        let d = compress(&file, &opts(f), &never).unwrap();
        let back = open(&d.bytes).unwrap().picture;
        assert_eq!((back.w, back.h), (480, 320), "{f:?}");
        assert_eq!(d.ext, possible("png", f)[0]);
        let s = score(&p, &d.bytes);
        assert!(s > 70.0, "{f:?}: {s}");
    }
}

#[test]
fn the_level_is_what_comes_out() {
    let p = photo(700, 500);
    let file = enc::png_lossless(&p, Effort::Trial).unwrap();
    let mut last = usize::MAX;
    for l in [Level::Max, Level::Balanced, Level::Small] {
        let d = compress(&file, &Options { wish: Wish::Look(l), ..opts(ImageFormat::Jpeg) }, &never).unwrap();
        let s = score(&p, &d.bytes);
        assert!((s - score_of(l)).abs() < 3.0, "{l:?}: {s}");
        assert!(d.bytes.len() < last);
        last = d.bytes.len();
    }
}

#[test]
fn a_photo_in_png_becomes_jpeg_and_a_screen_stays_png() {
    let d = compress(&enc::png_lossless(&photo(600, 400), Effort::Trial).unwrap(), &opts(ImageFormat::Original), &never).unwrap();
    assert_eq!(d.ext, "jpg");
    let p = screen(800, 600);
    let d = compress(&enc::png_lossless(&p, Effort::Trial).unwrap(), &opts(ImageFormat::Original), &never).unwrap();
    assert_eq!(d.ext, "png");
    assert!(score(&p, &d.bytes) > 90.0);
}

#[test]
fn a_well_packed_jpeg_is_only_packed_better() {
    let p = photo(900, 600);
    // a plain encoder at a low quality: encoding it again would only hurt
    let mut c = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    c.set_fastest_defaults();
    c.set_size(900, 600);
    c.set_quality(45.0);
    let mut c = c.start_compress(vec![]).unwrap();
    c.write_scanlines(&p.px).unwrap();
    let file = c.finish().unwrap();
    let d = compress(&file, &Options { wish: Wish::Look(Level::Max), ..opts(ImageFormat::Original) }, &never).unwrap();
    assert_eq!(d.notes, [Note::Lossless]);
    assert!(d.bytes.len() < file.len());
    assert_eq!(open(&d.bytes).unwrap().picture.px, open(&file).unwrap().picture.px, "not one pixel changed");
}

#[test]
fn damaged_files_are_errors() {
    let file = jpeg(&photo(600, 400), 80);
    for cut in [&file[..file.len() / 2], &file[..200], b"hello".as_slice(), b""] {
        assert!(matches!(compress(cut, &opts(ImageFormat::Original), &never), Err(Error::Unreadable(_))), "{}", cut.len());
        assert!(enc::repack_jpeg(cut).is_err());
    }
}

#[test]
fn half_a_file_is_an_error_in_every_format() {
    let p = photo(400, 300);
    for f in [Format::Jpeg, Format::Png, Format::Webp, Format::Avif, Format::Jxl] {
        let file = enc::encode(&p, f, Quality { q: 80, full_colour: false }, Effort::Trial).unwrap();
        assert!(open(&file).is_ok(), "{f:?}");
        assert!(open(&file[..file.len() * 6 / 10]).is_err(), "{f:?}");
    }
    for how in [imagia::Encode::Tiff, imagia::Encode::Bmp] {
        let file = enc::to_imagia(&p).unwrap().encode(how).unwrap();
        assert!(open(&file).is_ok(), "{how:?}");
        assert!(open(&file[..file.len() * 6 / 10]).is_err(), "{how:?}");
    }
}

#[test]
fn what_hangs_behind_a_photo_does_not_matter() {
    let mut file = jpeg(&photo(500, 300), 90);
    let alone = open(&file).unwrap().picture.px;
    // the film behind a moving photo, a second JPEG behind an HDR photo
    file.extend(b"\0\0\0\x18ftypmp42 not a picture \xff\xd9\xff\xd8");
    assert_eq!(open(&file).unwrap().picture.px, alone);
}

#[test]
fn the_size_limit_holds() {
    let file = enc::png_lossless(&photo(1200, 900), Effort::Trial).unwrap();
    for (f, t) in [(ImageFormat::Jpeg, 60_000), (ImageFormat::Webp, 40_000), (ImageFormat::Png, 150_000), (ImageFormat::Jpeg, 9_000)] {
        let d = compress(&file, &Options { target: Some(t), ..opts(f) }, &never).unwrap();
        assert!(d.bytes.len() as u64 <= t, "{f:?} {t}: {}", d.bytes.len());
        assert!(d.bytes.len() as u64 > t / 2, "{f:?} {t}: {} is far below", d.bytes.len());
    }
    assert_eq!(compress(&file, &Options { target: Some(300), ..opts(ImageFormat::Jpeg) }, &never).unwrap_err(), Error::TargetTooSmall);
}

/// A photo with a camera, a place, a turn and a comment.
fn with_story() -> Vec<u8> {
    let mut e = imagia::Exif::empty();
    e.set("Make", "Kamera").unwrap();
    e.set("Orientation", 6u16).unwrap();
    e.set("GPS:GPSLatitudeRef", "N").unwrap();
    e.set("GPS:GPSLatitude", imagia::Value::Rational(vec![(37, 1), (11, 1), (0, 1)])).unwrap();
    let m = imagia::Metadata { exif: Some(e.into_bytes()), xmp: Some(b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/></x:xmpmeta>".to_vec()), ..Default::default() };
    imagia::embed_metadata(&jpeg(&photo(600, 400), 97), &m).unwrap()
}

#[test]
fn what_the_file_says_follows_the_users_choice() {
    let file = with_story();
    for f in [ImageFormat::Original, ImageFormat::Webp, ImageFormat::Avif, ImageFormat::Png] {
        for choice in [Metadata::Keep, Metadata::StripGps, Metadata::StripAll] {
            let d = compress(&file, &Options { metadata: choice, ..opts(f) }, &never).unwrap();
            assert_eq!(d.size, (400, 600), "it stands upright now");
            let m = imagia::metadata(&d.bytes).unwrap();
            let e = m.exif.as_deref().map(|e| imagia::Exif::parse(e).unwrap());
            let at = format!("{f:?} {choice:?}");
            assert_eq!(e.as_ref().and_then(|e| e.make()), (choice != Metadata::StripAll).then(|| "Kamera".to_string()), "{at}");
            assert_eq!(e.as_ref().is_some_and(|e| e.entries().iter().any(|x| x.tag.ifd == imagia::Ifd::Gps)), choice == Metadata::Keep, "{at}");
            assert_eq!(m.xmp.is_some(), choice == Metadata::Keep, "{at}");
            assert!(e.and_then(|e| e.orientation()).is_none_or(|o| o == 1), "{at}: turned twice");
            let back = open(&d.bytes).unwrap().picture;
            assert_eq!((back.w, back.h), (400, 600), "{at}");
        }
    }
}

#[test]
fn an_untouched_file_loses_the_place_too() {
    let mut e = imagia::Exif::empty();
    e.set("GPS:GPSLatitude", imagia::Value::Rational(vec![(37, 1), (11, 1), (4242, 1)])).unwrap();
    let small = jpeg(&photo(500, 400), 20);
    let file = imagia::embed_metadata(&small, &imagia::Metadata { exif: Some(e.into_bytes()), ..Default::default() }).unwrap();
    let d = compress(&file, &Options { metadata: Metadata::StripGps, ..opts(ImageFormat::Original) }, &never).unwrap();
    assert!(matches!(d.notes[..], [Note::Lossless | Note::Kept]), "{:?}", d.notes);
    let place = [0u8, 0, 0x10, 0x92];
    let little = [0x92u8, 0x10, 0, 0];
    let head = &d.bytes[..d.bytes.len().min(2000)];
    assert!(!head.windows(4).any(|w| w == place || w == little), "the numbers are still in the file");
}

#[test]
fn notes_about_attachments_are_not_copied() {
    let x = b"<x:xmpmeta><rdf hdrgm:Version=\"1.0\" GContainer/></x:xmpmeta>".to_vec();
    let m = imagia::Metadata { xmp: Some(x), ..Default::default() };
    assert_eq!(meta::for_result(&m, Metadata::Keep, false).0.xmp, None);
}

#[test]
fn an_estimate_is_close_and_its_hint_gives_the_same() {
    let file = jpeg(&photo(2600, 1800), 95);
    let o = Options { edge: Some(2400), ..opts(ImageFormat::Original) };
    let e = estimate(&file, &o, &never).unwrap();
    let a = compress(&file, &o, &never).unwrap();
    let b = compress(&file, &Options { hint: e.hint, ..o }, &never).unwrap();
    let off = (e.bytes as f64 / a.bytes.len() as f64 - 1.0).abs();
    assert!(off < 0.12, "{} instead of {}", e.bytes, a.bytes.len());
    assert_eq!((a.quality, a.bytes.len()), (b.quality, b.bytes.len()));
}

#[test]
fn stopping_stops() {
    let file = jpeg(&photo(600, 400), 95);
    assert_eq!(compress(&file, &opts(ImageFormat::Original), &|| true).unwrap_err(), Error::Stopped);
}
