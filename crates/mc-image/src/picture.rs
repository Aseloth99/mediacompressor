//! An opened picture: upright, 8 bits per channel, 1 (gray), 3 (RGB) or 4 (RGBA) channels.
use fast_image_resize as fir;
use imagia::{ColorType, Decode, Format, Limits};

use crate::{Error, Result};

#[derive(Clone)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub channels: usize,
    pub px: Vec<u8>,
}

/// A picture with what its file said about it.
pub struct Opened {
    pub picture: Picture,
    pub format: Format,
    pub meta: imagia::Metadata,
}

/// Pictures above this are refused before anything is reserved (a small file can claim any size).
const LIMITS: Limits = Limits { max_side: 65_535, max_pixels: 400_000_000, max_bytes: 3 << 30 };

/// "jpeg", "heif" ...: what the file is, whatever its name says; None when it is no picture.
pub fn format_name(bytes: &[u8]) -> Option<&'static str> {
    Some(match imagia::Format::detect(bytes)? {
        imagia::Format::Jpeg => "jpeg",
        imagia::Format::Png => "png",
        imagia::Format::Webp => "webp",
        imagia::Format::Avif => "avif",
        imagia::Format::Heif => "heic",
        imagia::Format::Jxl => "jxl",
        imagia::Format::Tiff => "tiff",
        imagia::Format::Bmp => "bmp",
        imagia::Format::Gif => "gif",
        _ => "other",
    })
}

/// The size as it will be shown, from the header where the format allows it; for planning memory and the list.
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let i = imagia::info(bytes).ok()?;
    let turned = imagia::metadata(bytes).ok().and_then(|m| m.orientation).is_some_and(|o| {
        use imagia::ops::Orientation as O;
        matches!(o, O::Transpose | O::Rotate90 | O::Transverse | O::Rotate270)
    });
    Some(if turned { (i.height, i.width) } else { (i.width, i.height) })
}

pub fn open(bytes: &[u8]) -> Result<Opened> {
    let format = Format::detect(bytes).ok_or(Error::Unreadable("unknown format".into()))?;
    let meta = imagia::metadata(bytes).unwrap_or_default();
    let picture = match decode(bytes, format, &meta) {
        Ok(p) => p,
        // a second, independent decoder for the two formats that matter most
        Err(e) => match format {
            Format::Jpeg => second_jpeg(bytes, &meta),
            Format::Webp => second_webp(bytes),
            _ => None,
        }
        .ok_or(e)?,
    };
    Ok(Opened { picture, format, meta })
}

fn decode(bytes: &[u8], format: Format, meta: &imagia::Metadata) -> Result<Picture> {
    // inks have no place in a small picture for the screen: CMYK goes through its profile to sRGB
    let cmyk = format == Format::Jpeg && meta.icc.as_deref().is_some_and(|p| p.get(16..20) == Some(b"CMYK"));
    let run = |bytes: &[u8], strict| Decode::new(bytes).limits(LIMITS).orient(true).to_srgb(cmyk).strict(strict).run();
    let image = if format == Format::Jpeg {
        // half a photo with gray below must not pass for the photo. Phones hang a film or a brightness map behind the
        // picture; what lies behind its end is not looked at.
        run(bytes, true).or_else(|e| match jpeg_end(bytes) {
            Some(end) if end < bytes.len() => run(&bytes[..end], true),
            _ => Err(e),
        })
    } else {
        run(bytes, false)
    };
    from_imagia(image.map_err(|e| Error::Unreadable(e.to_string()))?)
}

/// Where the first picture of a JPEG file ends (behind its end marker).
fn jpeg_end(b: &[u8]) -> Option<usize> {
    let mut i = 2;
    loop {
        // the next marker; inside the packed pixels FF 00 is a byte and FF D0-D7 a restart
        while !(b.get(i)? == &0xFF && !matches!(b.get(i + 1)?, 0x00 | 0xFF | 0xD0..=0xD7)) {
            i += 1;
        }
        match b[i + 1] {
            0xD9 => return Some(i + 2),
            0x01 | 0xD8 => i += 2,
            _ => i += 2 + u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize,
        }
    }
}

pub(crate) fn from_imagia(image: imagia::Image) -> Result<Picture> {
    let image = if image.bits() == 8 { image } else { image.convert_bits(8).map_err(|e| Error::Unreadable(e.to_string()))? };
    let (w, h) = image.dimensions();
    let (channels, image) = match image.color() {
        ColorType::Gray => (1, image),
        ColorType::Rgb => (3, image),
        ColorType::Rgba => (4, image),
        _ => (4, image.to_color(ColorType::Rgba)),
    };
    let px = match image.into_pixels() {
        imagia::Pixels::U8(v) => v,
        imagia::Pixels::U16(v) => v.into_iter().map(|s| s.min(255) as u8).collect(),
    };
    if w == 0 || h == 0 || px.len() != w as usize * h as usize * channels {
        return Err(Error::Unreadable("empty picture".into()));
    }
    let mut p = Picture { w, h, channels, px };
    p.drop_useless_alpha();
    Ok(p)
}

fn second_jpeg(bytes: &[u8], meta: &imagia::Metadata) -> Option<Picture> {
    let r = std::panic::catch_unwind(|| {
        let mut d = mozjpeg::Decompress::new_mem(bytes).ok()?.rgb().ok()?;
        let (w, h) = (d.width() as u32, d.height() as u32);
        if w as u64 * h as u64 > LIMITS.max_pixels {
            return None;
        }
        let px: Vec<u8> = d.read_scanlines().ok()?;
        d.finish().ok()?;
        // it fills what is missing with gray and only warns
        crate::enc::repack_jpeg(bytes).ok()?;
        Some((w, h, px))
    });
    let (w, h, px) = r.ok().flatten()?;
    let mut image = imagia::Image::from_u8(w, h, ColorType::Rgb, px).ok()?;
    if let Some(o) = meta.orientation {
        image = image.apply_orientation(o);
    }
    from_imagia(image).ok()
}

fn second_webp(bytes: &[u8]) -> Option<Picture> {
    let (mut w, mut h) = (0i32, 0i32);
    // SAFETY: the decoder reads only `bytes`; it returns a buffer of w*h*4 bytes that is copied and freed.
    unsafe {
        let p = libwebp_sys::WebPDecodeRGBA(bytes.as_ptr(), bytes.len(), &mut w, &mut h);
        if p.is_null() {
            return None;
        }
        let px = std::slice::from_raw_parts(p, w as usize * h as usize * 4).to_vec();
        libwebp_sys::WebPFree(p.cast());
        let mut p = Picture { w: w as u32, h: h as u32, channels: 4, px };
        p.drop_useless_alpha();
        Some(p)
    }
}

impl Picture {
    pub fn pixels(&self) -> usize {
        self.w as usize * self.h as usize
    }

    pub fn transparent(&self) -> bool {
        self.channels == 4
    }

    /// Four channels only when something is really see-through.
    pub fn drop_useless_alpha(&mut self) {
        if self.channels == 4 && self.px.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
            self.px = self.px.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            self.channels = 3;
        }
    }

    /// One channel when every pixel is gray (a scan, a black and white photo saved in colour).
    pub fn gray(&self) -> Option<Picture> {
        match self.channels {
            1 => Some(self.clone()),
            3 if self.px.as_chunks::<3>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]) => {
                Some(Picture { px: self.px.as_chunks::<3>().0.iter().map(|p| p[0]).collect(), channels: 1, ..*self })
            }
            _ => None,
        }
    }

    pub fn to_rgb(&self) -> std::borrow::Cow<'_, [u8]> {
        match self.channels {
            3 => self.px.as_slice().into(),
            1 => self.px.iter().flat_map(|v| [*v; 3]).collect::<Vec<_>>().into(),
            // what shows through is white, as on paper: a logo turned into JPEG must not get a black ground
            _ => self.px.as_chunks::<4>().0.iter().flat_map(|p| over(p, 255)).collect::<Vec<_>>().into(),
        }
    }

    pub fn to_rgba(&self) -> std::borrow::Cow<'_, [u8]> {
        match self.channels {
            4 => self.px.as_slice().into(),
            3 => self.px.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect::<Vec<_>>().into(),
            _ => self.px.iter().flat_map(|v| [*v, *v, *v, 255]).collect::<Vec<_>>().into(),
        }
    }

    /// On white, without transparency.
    pub fn flattened(self) -> Picture {
        if self.channels != 4 {
            return self;
        }
        let px = self.to_rgb().into_owned();
        Picture { px, channels: 3, ..self }
    }

    /// Smaller with Lanczos; never bigger.
    pub fn fit(self, edge: Option<u32>) -> Result<Picture> {
        match edge {
            Some(e) if self.w.max(self.h) > e => {
                let k = e as f64 / self.w.max(self.h) as f64;
                self.scaled(k)
            }
            _ => Ok(self),
        }
    }

    pub fn scaled(&self, k: f64) -> Result<Picture> {
        let side = |v: u32| ((v as f64 * k).round() as u32).max(1);
        let (w, h) = (side(self.w), side(self.h));
        let kind = match self.channels {
            1 => fir::PixelType::U8,
            3 => fir::PixelType::U8x3,
            _ => fir::PixelType::U8x4,
        };
        let failed = |e: &dyn std::fmt::Display| Error::Encoder(e.to_string());
        let src = fir::images::ImageRef::new(self.w, self.h, &self.px, kind).map_err(|e| failed(&e))?;
        let mut dst = fir::images::Image::new(w, h, kind);
        fir::Resizer::new().resize(&src, &mut dst, None).map_err(|e| failed(&e))?;
        Ok(Picture { w, h, channels: self.channels, px: dst.into_vec() })
    }

    /// About `most` pixels of the picture, as squares taken evenly from all over it: enough to judge a quality without
    /// encoding everything. The squares lie on the 16-pixel grid of the encoders. None: the picture is small enough itself.
    pub fn sample(&self, most: usize) -> Option<Picture> {
        const SIDE: usize = 256;
        if self.pixels() <= most * 3 / 2 || (self.w as usize) < SIDE * 2 || (self.h as usize) < SIDE * 2 {
            return None;
        }
        let want = (most / (SIDE * SIDE)).max(4);
        let (w, h) = (self.w as usize, self.h as usize);
        // a grid of cells with the picture's shape
        let cols = ((want as f64 * w as f64 / h as f64).sqrt().round() as usize).clamp(1, w / SIDE);
        let rows = (want / cols).clamp(1, h / SIDE);
        let c = self.channels;
        let mut px = vec![0; cols * rows * SIDE * SIDE * c];
        for r in 0..rows {
            for k in 0..cols {
                // not always the middle: the squares wander inside their cells, so a pattern is not hit every time
                let shift = |cell: usize, seed: usize| (cell - SIDE) * ((seed * 5 + 3) % 8) / 7;
                let (cw, ch) = (w / cols, h / rows);
                let x = (k * cw + shift(cw, k + r * 3)) / 16 * 16;
                let y = (r * ch + shift(ch, r + k * 3)) / 16 * 16;
                for line in 0..SIDE {
                    let from = ((y + line) * w + x) * c;
                    let to = ((r * SIDE + line) * cols * SIDE + k * SIDE) * c;
                    px[to..to + SIDE * c].copy_from_slice(&self.px[from..from + SIDE * c]);
                }
            }
        }
        Some(Picture { w: (cols * SIDE) as u32, h: (rows * SIDE) as u32, channels: c, px })
    }

    /// A drawing, a screenshot, a page: large areas of exactly one colour. A photo never has them (its noise).
    pub fn is_graphic(&self) -> bool {
        let c = self.channels;
        let w = self.w as usize;
        let (mut same, mut all) = (0usize, 0usize);
        for row in self.px.chunks_exact(w * c).step_by(((self.h as usize) / 400).max(1)) {
            for pair in row.chunks_exact(c * 2) {
                all += 1;
                same += (pair[..c] == pair[c..]) as usize;
            }
        }
        all > 0 && same as f64 / all as f64 > 0.55
    }
}

fn over(p: &[u8; 4], ground: u32) -> [u8; 3] {
    let a = p[3] as u32;
    let mix = |v: u8| ((v as u32 * a + ground * (255 - a) + 127) / 255) as u8;
    [mix(p[0]), mix(p[1]), mix(p[2])]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A photo-like picture: soft shapes with noise.
    pub(crate) fn photo(w: u32, h: u32) -> Picture {
        let mut seed = 7u32;
        let mut px = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = (seed >> 28) as f32 - 8.0;
                let (fx, fy) = (x as f32 / 60.0, y as f32 / 45.0);
                let v = 128.0 + 60.0 * (fx.sin() * fy.cos()) + 30.0 * ((fx * 3.1 + fy).sin());
                px.extend([(v + n) as u8, (v * 0.8 + 30.0 + n) as u8, (200.0 - v * 0.6 + n) as u8]);
            }
        }
        Picture { w, h, channels: 3, px }
    }

    /// A screen-like picture: flat areas, thin lines, small "letters".
    pub(crate) fn screen(w: u32, h: u32) -> Picture {
        let mut px = vec![];
        for y in 0..h {
            for x in 0..w {
                let letter = y % 20 > 6 && y % 20 < 16 && x > 40 && x < w - 60 && (x * 7 + (y / 20) * 13) % 11 < 4 && (x + y) % 3 != 0;
                px.extend(if letter { [30u8, 30, 34] } else if y < 40 { [0, 120, 212] } else { [250, 250, 250] });
            }
        }
        Picture { w, h, channels: 3, px }
    }

    #[test]
    fn photos_and_screens_are_told_apart() {
        assert!(!photo(600, 400).is_graphic());
        assert!(screen(600, 400).is_graphic());
    }

    #[test]
    fn a_sample_is_smaller_and_made_of_the_picture() {
        let p = photo(3000, 2000);
        let s = p.sample(1_000_000).unwrap();
        assert!((600_000..1_300_000).contains(&s.pixels()), "{}x{}", s.w, s.h);
        assert!(photo(900, 700).sample(1_000_000).is_none());
        let mean = |p: &Picture| p.px.iter().map(|v| *v as f64).sum::<f64>() / p.px.len() as f64;
        assert!((mean(&p) - mean(&s)).abs() < 4.0);
    }

    #[test]
    fn transparency_lies_on_white() {
        let p = Picture { w: 2, h: 1, channels: 4, px: vec![10, 20, 30, 0, 100, 100, 100, 255] };
        assert_eq!(p.clone().flattened().px, [255, 255, 255, 100, 100, 100]);
        let mut q = Picture { w: 1, h: 1, channels: 4, px: vec![1, 2, 3, 255] };
        q.drop_useless_alpha();
        assert_eq!((q.channels, q.px), (3, vec![1, 2, 3]));
    }

    #[test]
    fn the_longest_edge_is_limited_and_nothing_grows() {
        let p = photo(1000, 500).fit(Some(400)).unwrap();
        assert_eq!((p.w, p.h), (400, 200));
        assert_eq!(photo(300, 200).fit(Some(400)).unwrap().w, 300);
    }
}
