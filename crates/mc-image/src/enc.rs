//! One encoder per format, each at one quality. The search for the quality is in `smart`.
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::picture::Picture;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Jpeg,
    Webp,
    Avif,
    Jxl,
    Png,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
            Format::Avif => "avif",
            Format::Jxl => "jxl",
            Format::Png => "png",
        }
    }
}

/// How much work goes into making a file small: `Trial` while the quality is being searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Trial,
    Final,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quality {
    pub q: u8,
    /// Colour in full resolution (red letters, drawings); otherwise halved, which nobody sees in a photo.
    pub full_colour: bool,
}

/// Some C encoders report an error by unwinding.
fn guarded<T>(what: &str, f: impl FnOnce() -> Option<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).ok().flatten().ok_or_else(|| Error::Encoder(what.into()))
}

pub fn encode(p: &Picture, format: Format, quality: Quality, effort: Effort) -> Result<Vec<u8>> {
    match format {
        Format::Jpeg => jpeg(p, quality, effort),
        Format::Webp => webp(p, quality, effort),
        Format::Avif => avif(p, quality, effort),
        Format::Jxl => jxl(p, quality),
        Format::Png => png_lossless(p, effort),
    }
}

fn jpeg(p: &Picture, quality: Quality, effort: Effort) -> Result<Vec<u8>> {
    let gray = p.channels == 1;
    let px = if gray { p.px.as_slice().into() } else { p.to_rgb() };
    guarded("JPEG", || {
        let mut c = mozjpeg::Compress::new(if gray { mozjpeg::ColorSpace::JCS_GRAYSCALE } else { mozjpeg::ColorSpace::JCS_RGB });
        c.set_size(p.w as usize, p.h as usize);
        c.set_quality(quality.q as f32);
        c.set_progressive_mode();
        c.set_optimize_coding(true);
        // trying many orders of the scans costs half of the time and gives about one percent
        c.set_optimize_scans(effort == Effort::Final);
        if !gray {
            let s = if quality.full_colour { (1, 1) } else { (2, 2) };
            c.set_chroma_sampling_pixel_sizes(s, s);
        }
        let mut c = c.start_compress(Vec::with_capacity(px.len() / 8)).ok()?;
        c.write_scanlines(&px).ok()?;
        c.finish().ok()
    })
}

fn webp_with(p: &Picture, set: impl FnOnce(&mut libwebp_sys::WebPConfig)) -> Option<Vec<u8>> {
    use libwebp_sys::*;
    if p.w > 16_383 || p.h > 16_383 {
        return None;
    }
    // SAFETY: plain C structs, initialised by the library's own functions before use; the picture is imported from a
    // buffer of exactly w*h*channels bytes; both are freed on every way out.
    unsafe {
        let mut c: WebPConfig = std::mem::zeroed();
        if WebPConfigInitInternal(&mut c, WebPPreset::WEBP_PRESET_DEFAULT, 75.0, WEBP_ENCODER_ABI_VERSION as i32) == 0 {
            return None;
        }
        set(&mut c);
        if WebPValidateConfig(&c) == 0 {
            return None;
        }
        let mut pic: WebPPicture = std::mem::zeroed();
        if !WebPPictureInit(&mut pic) {
            return None;
        }
        (pic.width, pic.height, pic.use_argb) = (p.w as i32, p.h as i32, 1);
        let imported = if p.channels == 4 {
            WebPPictureImportRGBA(&mut pic, p.px.as_ptr(), (p.w * 4) as i32)
        } else {
            WebPPictureImportRGB(&mut pic, p.to_rgb().as_ptr(), (p.w * 3) as i32)
        };
        let mut w: WebPMemoryWriter = std::mem::zeroed();
        WebPMemoryWriterInit(&mut w);
        pic.writer = Some(WebPMemoryWrite);
        pic.custom_ptr = (&raw mut w).cast();
        let out = (imported != 0 && WebPEncode(&c, &mut pic) != 0).then(|| std::slice::from_raw_parts(w.mem, w.size).to_vec());
        WebPPictureFree(&mut pic);
        WebPMemoryWriterClear(&mut w);
        out
    }
}

fn webp(p: &Picture, quality: Quality, effort: Effort) -> Result<Vec<u8>> {
    webp_with(p, |c| {
        (c.quality, c.alpha_quality) = (quality.q as f32, 100);
        c.method = if effort == Effort::Final { 6 } else { 4 };
        // halving the colour the careful way: thin red lines stay red
        c.use_sharp_yuv = 1;
    })
    .ok_or_else(|| Error::Encoder("WebP".into()))
}

/// Every pixel as it is: for screenshots and drawings often the smallest too.
pub fn webp_lossless(p: &Picture) -> Result<Vec<u8>> {
    webp_with(p, |c| (c.lossless, c.quality, c.method, c.exact) = (1, 75.0, 4, 0)).ok_or_else(|| Error::Encoder("WebP".into()))
}

fn avif(p: &Picture, quality: Quality, effort: Effort) -> Result<Vec<u8>> {
    let (w, h) = (p.w as usize, p.h as usize);
    let e = ravif::Encoder::new()
        .with_quality(quality.q as f32)
        .with_alpha_quality((quality.q as f32 + 10.0).min(100.0))
        .with_speed(if effort == Effort::Final { 6 } else { 8 })
        .with_num_threads(None);
    let done = if p.channels == 4 {
        let px: Vec<rgb::RGBA8> = p.px.as_chunks::<4>().0.iter().map(|c| rgb::RGBA8::new(c[0], c[1], c[2], c[3])).collect();
        e.encode_rgba(imgref::Img::new(&px, w, h))
    } else {
        let px: Vec<rgb::RGB8> = p.to_rgb().as_chunks::<3>().0.iter().map(|c| rgb::RGB8::new(c[0], c[1], c[2])).collect();
        e.encode_rgb(imgref::Img::new(&px, w, h))
    };
    done.map(|d| d.avif_file).map_err(|e| Error::Encoder(e.to_string()))
}

pub(crate) fn to_imagia(p: &Picture) -> Result<imagia::Image> {
    let color = match p.channels {
        1 => imagia::ColorType::Gray,
        3 => imagia::ColorType::Rgb,
        _ => imagia::ColorType::Rgba,
    };
    imagia::Image::from_u8(p.w, p.h, color, p.px.clone()).map_err(|e| Error::Encoder(e.to_string()))
}

fn jxl(p: &Picture, quality: Quality) -> Result<Vec<u8>> {
    to_imagia(p)?.encode(imagia::Encode::JxlLossy { quality: quality.q }).map_err(|e| Error::Encoder(e.to_string()))
}

fn shrink_png(file: &[u8], effort: Effort) -> Result<Vec<u8>> {
    let mut o = oxipng::Options::from_preset(if effort == Effort::Final { 3 } else { 1 });
    o.optimize_alpha = true;
    o.force = true;
    oxipng::optimize_from_memory(file, &o).map_err(|e| Error::Encoder(e.to_string()))
}

pub fn png_lossless(p: &Picture, effort: Effort) -> Result<Vec<u8>> {
    use oxipng::{BitDepth, ColorType, RawImage};
    let color = match p.channels {
        1 => ColorType::Grayscale { transparent_shade: None },
        3 => ColorType::RGB { transparent_color: None },
        _ => ColorType::RGBA,
    };
    let mut o = oxipng::Options::from_preset(if effort == Effort::Final { 3 } else { 1 });
    o.optimize_alpha = true;
    RawImage::new(p.w, p.h, color, BitDepth::Eight, p.px.clone())
        .and_then(|r| r.create_optimized_png(&o))
        .map_err(|e| Error::Encoder(e.to_string()))
}

/// At most 256 colours, chosen for the picture, with the errors spread (dithered).
pub fn png_palette(p: &Picture, effort: Effort) -> Result<Vec<u8>> {
    let file = to_imagia(p)?
        .encode(imagia::Encode::PngQuantizedWith { colors: 256, dither: true, quantizer: imagia::Quantizer::MedianCut })
        .map_err(|e| Error::Encoder(e.to_string()))?;
    shrink_png(&file, effort)
}

/// A PNG as it is, only packed better.
pub fn repack_png(file: &[u8]) -> Result<Vec<u8>> {
    shrink_png(file, Effort::Final)
}

/// The same JPEG, coefficient for coefficient, packed better: every pixel stays. Metadata of the file is not copied.
pub fn repack_jpeg(file: &[u8]) -> Result<Vec<u8>> {
    use mozjpeg_sys::*;
    use std::ptr;

    extern "C-unwind" fn fail(_: &mut jpeg_common_struct) {
        std::panic::resume_unwind(Box::new("jpeg"));
    }
    /// Nothing is printed; a warning (below 0) is counted.
    extern "C-unwind" fn count(c: &mut jpeg_common_struct, level: std::ffi::c_int) {
        if level < 0 {
            // SAFETY: set by us before the first call of the library.
            unsafe { (*c.err).num_warnings += 1 };
        }
    }

    struct Both {
        d: jpeg_decompress_struct,
        c: jpeg_compress_struct,
        out: *mut u8,
        len: std::ffi::c_ulong,
    }
    impl Drop for Both {
        fn drop(&mut self) {
            // SAFETY: both structs were created before this value was handed out; the buffer comes from the library's malloc.
            unsafe {
                jpeg_destroy_compress(&mut self.c);
                jpeg_destroy_decompress(&mut self.d);
                if !self.out.is_null() {
                    libc_free(self.out.cast());
                }
            }
        }
    }
    unsafe extern "C" {
        #[link_name = "free"]
        fn libc_free(p: *mut std::ffi::c_void);
    }

    guarded("JPEG", || {
        // SAFETY: the documented order of calls of libjpeg's lossless transcoding; the structs live in a box that does not
        // move, errors unwind to `guarded` and `Both` frees everything on the way.
        unsafe {
            let mut err_d: Box<jpeg_error_mgr> = Box::new(std::mem::zeroed());
            let mut err_c: Box<jpeg_error_mgr> = Box::new(std::mem::zeroed());
            for e in [&mut err_d, &mut err_c] {
                jpeg_std_error(e);
                e.error_exit = Some(fail);
                e.emit_message = Some(count);
            }
            let mut b: Box<Both> = Box::new(Both { d: std::mem::zeroed(), c: std::mem::zeroed(), out: ptr::null_mut(), len: 0 });
            b.d.common.err = &mut *err_d;
            b.c.common.err = &mut *err_c;
            jpeg_create_decompress(&mut b.d);
            jpeg_create_compress(&mut b.c);
            let Both { d, c, out, len } = &mut *b;
            jpeg_mem_src(d, file.as_ptr(), file.len() as _);
            if jpeg_read_header(d, 1) != 1 {
                return None;
            }
            let coefficients = jpeg_read_coefficients(d);
            // a warning here means a damaged file: its missing part must not be written as if it were the picture
            if coefficients.is_null() || (*d.common.err).num_warnings > 0 {
                return None;
            }
            jpeg_copy_critical_parameters(d, c);
            c.optimize_coding = 1;
            jpeg_c_set_bool_param(c, J_BOOLEAN_PARAM::JBOOLEAN_OPTIMIZE_SCANS, 1);
            jpeg_simple_progression(c);
            jpeg_mem_dest(c, out, len);
            jpeg_write_coefficients(c, coefficients);
            jpeg_finish_compress(c);
            jpeg_finish_decompress(d);
            let done = std::slice::from_raw_parts(*out, *len as usize).to_vec();
            drop(b);
            drop((err_d, err_c));
            Some(done)
        }
    })
}
