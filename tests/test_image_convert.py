"""Resim cikti bicimi (JPEG/WebP/AVIF/JPEG XL), ust veri secimi (koru / konumu sil / hepsini sil) ve boyut siniri;
is kuyrugunda bicim cevirisiyle ad cakismalari; komut satiri secenekleri."""

from __future__ import annotations

import io
import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, os.path.dirname(__file__))
from _support import SignalLog, TempDirTestCase, make_image  # noqa: E402

import piexif  # noqa: E402
from PIL import Image, ImageCms  # noqa: E402

from src import cli  # noqa: E402
from src.core import job_manager  # noqa: E402
from src.core.image_compressor import (  # noqa: E402
    NOTE_EXIF_DROPPED, TARGET_IMAGE_TOO_SMALL, ImageCompressor, format_available, image_output_path, normalize_format,
)
from src.utils.cli_io import ListWriter  # noqa: E402

try:
    import pillow_heif  # noqa: F401
    HAS_HEIF = True
except ImportError:
    HAS_HEIF = False


def gps_exif() -> bytes:
    zeroth = {piexif.ImageIFD.Make: b"TestMake", piexif.ImageIFD.Model: b"TestModel"}
    exif_ifd = {piexif.ExifIFD.DateTimeOriginal: b"2026:06:01 10:00:00"}
    gps = {piexif.GPSIFD.GPSLatitudeRef: b"N", piexif.GPSIFD.GPSLatitude: ((41, 1), (0, 1), (30, 1)),
           piexif.GPSIFD.GPSLongitudeRef: b"E", piexif.GPSIFD.GPSLongitude: ((28, 1), (58, 1), (40, 1))}
    return piexif.dump({"0th": zeroth, "Exif": exif_ifd, "GPS": gps, "1st": {}, "thumbnail": None})


def photo(size=(320, 240)) -> Image.Image:
    """Gürültülü ama düzgün (sıkıştırılabilir) bir fotoğraf benzeri."""
    base = Image.linear_gradient("L").resize(size).convert("RGB")
    noise = Image.effect_noise(size, 40).convert("RGB")
    return Image.blend(base, noise, 0.35)


def exif_of(path: str) -> Image.Exif:
    with Image.open(path) as img:
        return img.getexif()


class FormatHelpersTests(unittest.TestCase):
    def test_normalize_and_output_path(self) -> None:
        self.assertEqual(normalize_format(None), "original")
        self.assertEqual(normalize_format("WEBP"), "webp")
        self.assertEqual(normalize_format("png"), "original", "PNG seçenek değil")
        self.assertEqual(image_output_path(r"o\a.png", "webp"), r"o\a.webp")
        self.assertEqual(image_output_path(r"o\a.heic", "jxl"), r"o\a.jxl")
        self.assertEqual(image_output_path(r"o\a.JPEG", "jpeg"), r"o\a.JPEG", "JPEG uzantısı korunur")
        self.assertEqual(image_output_path(r"o\a.png", "jpeg"), r"o\a.jpg")
        self.assertEqual(image_output_path(r"o\a.png", "original"), r"o\a.png")

    def test_this_build_writes_every_offered_format(self) -> None:
        for fmt in ("jpeg", "webp", "avif", "jxl"):
            self.assertTrue(format_available(fmt), fmt)


class ConvertTests(TempDirTestCase):
    def setUp(self) -> None:
        super().setUp()
        self.jpg = str(self.tmp / "foto.jpg")
        icc = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()
        photo().save(self.jpg, "JPEG", quality=95, exif=gps_exif(), icc_profile=icc)
        self.out = self.tmp / "out"
        self.out.mkdir()  # klasörü iş yöneticisi açar

    def run_compress(self, src, name, **kw):
        ok, result = ImageCompressor.compress(src, str(self.out / name), **kw)
        self.assertTrue(ok, result)
        return result

    def test_each_format_is_really_that_format(self) -> None:
        for fmt, ext, pil in (("jpeg", ".jpg", "JPEG"), ("webp", ".webp", "WEBP"), ("avif", ".avif", "AVIF"),
                              ("jxl", ".jxl", None)):
            with self.subTest(fmt=fmt):
                out = self.run_compress(self.jpg, "foto.jpg", out_format=fmt)
                self.assertEqual(Path(out).suffix, ext)
                if pil:
                    with Image.open(out) as img:
                        self.assertEqual(img.format, pil)
                        self.assertEqual(img.size, (320, 240))
                else:
                    import imagecodecs

                    data = Path(out).read_bytes()
                    self.assertEqual(imagecodecs.jpegxl_decode(data).shape[:2], (240, 320))

    def test_transparent_png(self) -> None:
        png = make_image(self.tmp / "logo.png", size=(80, 60), fmt="PNG", mode="RGBA", noise=False)
        out = self.run_compress(png, "logo.png", out_format="jpeg")
        with Image.open(out) as img:
            self.assertEqual((img.format, img.mode), ("JPEG", "RGB"))
            self.assertEqual(img.getpixel((5, 5)), (255, 255, 255), "saydam alan beyaz olur (siyah değil)")
        out = self.run_compress(png, "logo2.png", out_format="webp")
        with Image.open(out) as img:
            self.assertEqual(img.mode, "RGBA", "WebP saydamlığı korur")
            self.assertEqual(img.getpixel((5, 5))[3], 0)

    def test_metadata_keep_strip_gps_strip_all(self) -> None:
        kept = exif_of(self.run_compress(self.jpg, "k.jpg", metadata="keep"))
        self.assertIn(0x8825, kept, "koru: GPS kalır")
        no_gps = exif_of(self.run_compress(self.jpg, "g.jpg", metadata="strip_gps"))
        self.assertNotIn(0x8825, no_gps)
        self.assertEqual(no_gps.get(0x010F), "TestMake", "konum dışı EXIF kalır")
        self.assertEqual(no_gps.get_ifd(0x8769).get(0x9003), "2026:06:01 10:00:00", "çekim tarihi kalır")
        out = self.run_compress(self.jpg, "a.jpg", metadata="strip_all")
        self.assertEqual(len(exif_of(out)), 0)
        with Image.open(out) as img:
            self.assertTrue(img.info.get("icc_profile"), "renk profili kalır (renkler kaymasın)")

    def test_keep_now_writes_exif_into_webp_and_avif(self) -> None:
        for fmt in ("webp", "avif"):
            with self.subTest(fmt=fmt):
                out = self.run_compress(self.jpg, f"x_{fmt}.jpg", out_format=fmt, metadata="keep")
                self.assertEqual(exif_of(out).get(0x010F), "TestMake")
                out = self.run_compress(self.jpg, f"y_{fmt}.jpg", out_format=fmt, metadata="strip_gps")
                self.assertNotIn(0x8825, exif_of(out))
                self.assertEqual(exif_of(out).get(0x010F), "TestMake")

    @unittest.skipUnless(HAS_HEIF, "pillow_heif yok")
    def test_heic_to_webp_drops_gps_on_request(self) -> None:
        heic = str(self.tmp / "iphone.heic")
        photo().save(heic, "HEIF", exif=gps_exif())
        out = self.run_compress(heic, "iphone.heic", out_format="webp", metadata="strip_gps")
        self.assertEqual(Path(out).name, "iphone.webp")
        self.assertNotIn(0x8825, exif_of(out))

    def test_size_limit_is_met(self) -> None:
        big = str(self.tmp / "big.jpg")
        photo((1600, 1200)).save(big, "JPEG", quality=98)
        for fmt, target in (("original", 120_000), ("webp", 80_000), ("avif", 50_000), ("jxl", 90_000)):
            with self.subTest(fmt=fmt):
                self.assertGreater(Path(big).stat().st_size, target)
                out = self.run_compress(big, f"b_{fmt}.jpg", out_format=fmt, target_bytes=target, max_width=2400,
                                        max_height=2400)
                size = Path(out).stat().st_size
                self.assertLessEqual(size, target)
                self.assertGreater(size, target * 0.5, "kalite gereksiz yere düşürülmez")

    def test_tight_limit_shrinks_the_picture(self) -> None:
        big = str(self.tmp / "big.jpg")
        photo((1600, 1200)).save(big, "JPEG", quality=98)
        out = self.run_compress(big, "s.jpg", target_bytes=25_000)
        self.assertLessEqual(Path(out).stat().st_size, 25_000)
        with Image.open(out) as img:
            self.assertLess(img.width, 1600)
            self.assertAlmostEqual(img.width / img.height, 4 / 3, places=1, msg="en-boy oranı korunur")

    def test_impossible_limit_fails_without_a_file(self) -> None:
        ok, msg = ImageCompressor.compress(self.jpg, str(self.out / "x.jpg"), target_bytes=300)
        self.assertFalse(ok)
        self.assertIn(TARGET_IMAGE_TOO_SMALL, msg)
        self.assertEqual(list(self.out.iterdir()), [], "yarım dosya kalmaz")

    def test_small_image_under_limit_is_untouched_by_the_limit(self) -> None:
        normal = Path(self.run_compress(self.jpg, "n.jpg")).read_bytes()
        limited = Path(self.run_compress(self.jpg, "l.jpg", target_bytes=10_000_000)).read_bytes()
        self.assertEqual(normal, limited)


XMP = (b'<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF '
       b'xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description '
       b'xmlns:exif="http://ns.adobe.com/exif/1.0/" exif:GPSLatitude="41,0.5N" exif:GPSLongitude="28,58.6E"/>'
       b'</rdf:RDF></x:xmpmeta><?xpacket end="w"?>')


class StripEverywhereTests(TempDirTestCase):
    """Konumu Sil / Tümünü Sil her çıktı biçiminde (AVIF dahil) EXIF GPS'i, XMP'deki konumu ve JPEG yorumunu siler;
    Koru hepsini taşır."""

    SOURCES = (("jpg", "JPEG", {"comment": b"YORUMGIZLI", "quality": 92}), ("webp", "WEBP", {}),
               ("avif", "AVIF", {}))

    def scan(self, path: str) -> set:
        raw = Path(path).read_bytes()
        found = {name for name, needle in (("make", b"TestMake"), ("xmp", b"GPSLatitude"), ("comment", b"YORUMGIZLI"))
                 if needle in raw}
        if Path(path).suffix != ".jxl" and exif_of(path).get_ifd(0x8825):
            found.add("gps")
        return found

    def test_every_source_and_output_format(self) -> None:
        for ext, pil, extra in self.SOURCES:
            src = str(self.tmp / f"kaynak.{ext}")
            photo().save(src, pil, exif=gps_exif(), xmp=XMP, **extra)
            self.assertTrue({"gps", "xmp", "make"} <= self.scan(src), ext)
            for fmt in ("original", "jpeg", "webp", "avif", "jxl"):
                for mode in ("keep", "strip_gps", "strip_all"):
                    with self.subTest(src=ext, fmt=fmt, mode=mode):
                        out_dir = self.tmp / f"{ext}_{fmt}_{mode}"
                        out_dir.mkdir()
                        ok, out = ImageCompressor.compress(src, str(out_dir / f"kaynak.{ext}"), out_format=fmt,
                                                           metadata=mode)
                        self.assertTrue(ok, out)
                        found = self.scan(out)
                        if mode != "keep" or out.endswith(".jxl"):
                            self.assertFalse(found & {"gps", "xmp", "comment"}, found)
                        if mode == "strip_gps" and not out.endswith(".jxl"):
                            self.assertIn("make", found, "konum dışındaki EXIF kalır")
                        if mode == "strip_all":
                            self.assertNotIn("make", found)
                        if mode == "keep" and not out.endswith(".jxl"):
                            self.assertTrue({"gps", "xmp", "make"} <= found, found)
                            if ext == "jpg" and out.endswith(".jpg"):
                                self.assertIn("comment", found)

    def test_unreadable_exif_is_dropped_and_reported(self) -> None:
        src = str(self.tmp / "bozuk.jpg")
        photo().save(src, "JPEG", exif=b"Exif\x00\x00bozuk-bir-exif" + b"GPS" * 20)
        notes: list = []
        out = self.tmp / "o"
        out.mkdir()
        ok, res = ImageCompressor.compress(src, str(out / "bozuk.jpg"), metadata="strip_gps", notes=notes)
        self.assertTrue(ok, res)
        self.assertEqual(notes, [NOTE_EXIF_DROPPED])
        self.assertNotIn(b"bozuk-bir-exif", Path(res).read_bytes())
        notes = []
        ImageCompressor.compress(src, str(out / "k.jpg"), metadata="keep", notes=notes)
        self.assertEqual(notes, [])

    def test_size_limit_drops_the_exif_thumbnail(self) -> None:
        thumb = io.BytesIO()
        photo((320, 240)).save(thumb, "JPEG", quality=95)
        exif = piexif.dump({"0th": {piexif.ImageIFD.Make: b"TestMake"}, "Exif": {}, "GPS": {},
                            "1st": {piexif.ImageIFD.Compression: 6}, "thumbnail": thumb.getvalue()})
        src = str(self.tmp / "t.jpg")
        photo((1600, 1200)).save(src, "JPEG", quality=95, exif=exif)
        out = self.tmp / "o"
        out.mkdir()
        ok, res = ImageCompressor.compress(src, str(out / "a.jpg"), metadata="keep")
        self.assertTrue(piexif.load(res)["thumbnail"], "sınırsızken küçük resim kalır")
        ok, res = ImageCompressor.compress(src, str(out / "b.jpg"), metadata="keep", target_bytes=150_000)
        self.assertTrue(ok, res)
        self.assertLessEqual(Path(res).stat().st_size, 150_000)
        self.assertFalse(piexif.load(res)["thumbnail"], "sınırda yer resme kalsın")
        self.assertEqual(exif_of(res).get(0x010F), "TestMake")

    def test_jxl_converts_wide_gamut_colors_to_srgb(self) -> None:
        import imagecodecs

        adobe_path = Path(os.environ.get("WINDIR", "C:\\Windows")) / "System32/spool/drivers/color/AdobeRGB1998.icc"
        if not adobe_path.is_file():
            self.skipTest("Adobe RGB profili yok")
        adobe = adobe_path.read_bytes()
        src = str(self.tmp / "genis.png")
        Image.new("RGB", (64, 64), (40, 180, 60)).save(src, "PNG", icc_profile=adobe)
        out = self.tmp / "o"
        out.mkdir()
        ok, res = ImageCompressor.compress(src, str(out / "genis.png"), out_format="jxl")
        self.assertTrue(ok, res)
        got = imagecodecs.jpegxl_decode(Path(res).read_bytes())[32, 32].tolist()
        with Image.open(src) as img:
            expected = ImageCms.profileToProfile(
                img.convert("RGB"), ImageCms.ImageCmsProfile(io.BytesIO(adobe)),
                ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")),
            ).getpixel((32, 32))
        self.assertNotEqual(tuple(expected), (40, 180, 60), "örnek renk gerçekten farklı")
        for a, b in zip(got, expected):
            self.assertLess(abs(a - b), 6)


class JobConversionTests(TempDirTestCase):
    def _settings(self, sources, **extra) -> dict:
        s = {
            "sources": [str(p) for p in sources], "output_dir": str(self.tmp / "out"), "file_type": "all",
            "scan_subfolders": False, "ffmpeg_path": None, "ffprobe_path": None, "gpu_mode": "cpu", "codec": "h264",
            "bitrate": "auto", "crf": 24, "preset": "slow", "audio_bitrate": "128k", "video_res": None,
            "image_res": None, "image_quality": None, "keep_order": True, "lang": "en",
        }
        s.update(extra)
        return s

    def run_job(self, sources, **extra):
        worker = job_manager.JobWorker(self._settings(sources, **extra))
        log = SignalLog(worker)
        worker._run_inner()
        return worker, log

    def test_two_sources_converted_to_one_name_both_survive(self) -> None:
        a = make_image(self.tmp / "in" / "a.jpg", size=(200, 100))
        b = make_image(self.tmp / "in" / "a.png", size=(100, 50), fmt="PNG")
        _w, log = self.run_job([a, b], image_format="webp")
        self.assertEqual(log.statuses(), ["ok", "ok"])
        names = {Path(p).name: Path(extra["path"]).name for p, _s, extra in log.done}
        self.assertEqual(names, {"a.jpg": "a.webp", "a.png": "a (png).webp"})
        with Image.open(self.tmp / "out" / "a.webp") as first, Image.open(self.tmp / "out" / "a (png).webp") as second:
            self.assertEqual((first.size, second.size), ((200, 100), (100, 50)))

    def test_the_source_that_keeps_its_name_owns_it(self) -> None:
        png = make_image(self.tmp / "in" / "a.png", size=(100, 50), fmt="PNG")
        webp = make_image(self.tmp / "in" / "a.webp", size=(200, 100), fmt="WEBP")
        _w, log = self.run_job([png, webp], image_format="webp")
        names = {Path(p).name: Path(extra["path"]).name for p, _s, extra in log.done}
        self.assertEqual(names, {"a.webp": "a.webp", "a.png": "a (png).webp"}, "kuyrukta önce gelse de")

    def test_dropped_exif_is_logged(self) -> None:
        src = self.tmp / "in" / "x.jpg"
        src.parent.mkdir(parents=True, exist_ok=True)
        photo().save(src, "JPEG", exif=b"Exif\x00\x00bozuk")
        _w, log = self.run_job([src], metadata="strip_gps")
        self.assertEqual(log.statuses(), ["ok"])
        self.assertEqual(log.done[0][2].get("notes"), [NOTE_EXIF_DROPPED])
        self.assertTrue(any("x.jpg" in line and "EXIF" in line for line in log.logs), log.logs)

    def test_second_run_skips_converted_outputs(self) -> None:
        a = make_image(self.tmp / "in" / "a.jpg", size=(120, 80))
        self.run_job([a], image_format="avif")
        _w, log = self.run_job([a], image_format="avif")
        self.assertEqual(log.statuses(), ["skip"], "a.avif zaten var")
        _w, log = self.run_job([a], image_format="jxl")
        self.assertEqual(log.statuses(), ["ok"], "başka biçim: yeni çıktı")

    def test_image_limit_error_is_explained(self) -> None:
        a = make_image(self.tmp / "in" / "a.jpg", size=(400, 300))
        _w, log = self.run_job([a], target_bytes=300)
        self.assertEqual(log.statuses(), ["fail"])
        self.assertIn("could not be fitted into 0.3 KB", str(log.done[0][2]) + " ".join(log.logs))


class CliOptionTests(TempDirTestCase):
    def run_cli(self, *argv):
        writer = ListWriter()
        code = cli.main(list(argv), writer=writer)
        return code, writer.lines

    def test_target_size_values(self) -> None:
        self.assertEqual(cli._target_size("discord"), ("discord", 10_000_000))
        self.assertEqual(cli._target_size("Email"), ("email", 20_000_000))
        self.assertEqual(cli._target_size("25MB"), ("25mb", 25_000_000))
        self.assertEqual(cli._target_size("8,5"), ("8.5mb", 8_500_000))
        self.assertEqual(cli._target_size("500KB"), ("0.5mb", 500_000))
        self.assertEqual(cli._target_size("off"), ("off", None))
        for bad in ("huge", "-3", "9000mb"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                cli._target_size(bad)

    def test_bad_values_are_usage_errors(self) -> None:
        img = make_image(self.tmp / "p.jpg")
        for args in (("--target-size", "huge"), ("--image-format", "bmp"), ("--metadata", "nope")):
            with self.subTest(args=args):
                code, lines = self.run_cli("compress", img, "--out", str(self.tmp / "o"), *args)
                self.assertNotEqual(code, 0)
                self.assertFalse(lines[-1]["ok"])

    def test_real_run_with_all_three_options(self) -> None:
        src = str(self.tmp / "foto.jpg")
        photo((1600, 1200)).save(src, "JPEG", quality=98, exif=gps_exif())
        code, lines = self.run_cli("compress", src, "--out", str(self.tmp / "o"), "--image-format", "webp",
                                   "--target-size", "100KB", "--metadata", "strip-location")
        result = lines[-1]
        self.assertEqual(code, 0, result)
        self.assertEqual({k: result["settings"][k] for k in ("target_size", "target_bytes", "image_format",
                                                             "metadata")},
                         {"target_size": "0.1mb", "target_bytes": 100_000, "image_format": "webp",
                          "metadata": "strip-location"})
        out = result["files"][0]["output"]
        self.assertTrue(out.endswith("foto.webp"), out)
        self.assertLessEqual(os.path.getsize(out), 100_000)
        self.assertNotIn(0x8825, exif_of(out))

    def test_help_lists_the_new_options(self) -> None:
        code, lines = self.run_cli("help", "compress")
        text = repr(lines)
        for name in ("--target-size", "--image-format", "--metadata", "whatsapp", "strip-location"):
            self.assertIn(name, text)


if __name__ == "__main__":
    unittest.main()
