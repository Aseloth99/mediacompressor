"""Videoda boyut siniri ve ust veri: komut kurulumu (iki gecis, ust veri), deneme dongusu (sahte ffmpeg) ve gercek
ffmpeg ile uctan uca (PATH'te ffmpeg/ffprobe + libx264 varsa; yoksa atlanir). GPU kodlayicilari varsa onlar da denenir.
"""

from __future__ import annotations

import glob
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(__file__))
from _support import AUTO_BITRATE, TempDirTestCase  # noqa: E402

from src.core import target_size as ts  # noqa: E402
from src.core import video_compressor as vcm  # noqa: E402
from src.core.atomic_output import CANCELLED  # noqa: E402
from src.core.gpu_detector import probe_encoder, reset_probe_cache  # noqa: E402
from src.core.job_manager import JobWorker  # noqa: E402
from src.core.video_compressor import VideoCompressor, metadata_args  # noqa: E402

FFMPEG = shutil.which("ffmpeg")
FFPROBE = shutil.which("ffprobe")


def _encoders() -> str:
    if not FFMPEG:
        return ""
    try:
        return subprocess.run([FFMPEG, "-nostdin", "-hide_banner", "-encoders"], capture_output=True, text=True,
                              timeout=30, stdin=subprocess.DEVNULL).stdout
    except Exception:  # noqa: BLE001
        return ""


ENCODERS = _encoders()
READY = bool(FFMPEG and FFPROBE and " libx264 " in ENCODERS)


def _make_clip(path: str, seconds: int = 6, size: str = "640x360", rate: int = 25, crf: int = 8, meta=()) -> None:
    cmd = [
        FFMPEG, "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", f"testsrc2=size={size}:rate={rate}:duration={seconds}",
        "-f", "lavfi", "-i", f"sine=frequency=440:duration={seconds}",
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", str(crf), "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "128k", "-shortest",
    ]
    for key, value in meta:
        cmd += ["-metadata", f"{key}={value}"]
    subprocess.run(cmd + [path], check=True, timeout=120, stdin=subprocess.DEVNULL)


def _probe(path: str) -> dict:
    out = subprocess.run(
        [FFPROBE, "-v", "error", "-show_entries", "format_tags:stream=codec_type,width,height,avg_frame_rate",
         "-of", "json", path], capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL,
    ).stdout
    return json.loads(out)


# --------------------------------------------------------------------------------------------- komut kurulumu
class CommandTests(unittest.TestCase):
    def setUp(self) -> None:
        self.vc = VideoCompressor("ffmpeg")

    def cmd(self, **kw):
        args = dict(src="in.mp4", dst="out.mp4", gpu_mode="cpu", codec="h264", bitrate="900k", crf=24,
                    preset="slow", audio_bitrate="128k", max_width=1280,
                    streams=[{"index": 0, "type": "video", "codec": "h264", "pix_fmt": "yuv420p", "width": 1920,
                              "height": 1080},
                             {"index": 1, "type": "audio", "codec": "aac"},
                             {"index": 2, "type": "subtitle", "codec": "mov_text"}])
        args.update(kw)
        return self.vc.build_cmd(**args)

    def test_first_pass_writes_nothing_and_skips_audio(self) -> None:
        cmd = self.cmd(two_pass=(1, r"C:\t\pass"))
        self.assertEqual(cmd[-3:], ["-f", "null", os.devnull])
        self.assertIn("-an", cmd)
        self.assertNotIn("-c:a", cmd)
        self.assertNotIn("-movflags", cmd)
        self.assertNotIn("0:a?", cmd)
        self.assertNotIn("-c:s", cmd, "1. geçişte altyazı da yok")
        i = cmd.index("-pass")
        self.assertEqual(cmd[i:i + 4], ["-pass", "1", "-passlogfile", r"C:\t\pass"])
        self.assertIn("scale='if(gt(iw,1280),1280,iw)':-2", ",".join(cmd), "aynı ölçek iki geçişte de")

    def test_second_pass_writes_the_real_output(self) -> None:
        cmd = self.cmd(two_pass=(2, "p"), metadata="strip_gps")
        self.assertEqual(cmd[-1], "out.mp4")
        self.assertEqual(cmd[cmd.index("-pass") + 1], "2")
        self.assertIn("-c:a", cmd)
        self.assertIn("-movflags", cmd)
        self.assertIn("location=", cmd)

    def test_metadata_policies(self) -> None:
        self.assertEqual(metadata_args(None), [])
        self.assertEqual(metadata_args("keep"), ["-map_metadata", "0"])
        self.assertEqual(metadata_args("strip_all"), ["-map_metadata", "-1"])
        gps = metadata_args("strip_gps")
        self.assertEqual(gps[:2], ["-map_metadata", "0"], "konum dışındaki her şey (tarih dahil) kalır")
        for key in ("location", "location-eng", "com.apple.quicktime.location.ISO6709"):
            self.assertIn(f"{key}=", gps)
        self.assertNotIn("-map_metadata", self.cmd(), "None: ffmpeg'in varsayılanı (eski komut aynen)")
        self.assertIn("-map_metadata", self.cmd(metadata="keep"))
        self.assertEqual(self.cmd(metadata="keep")[-1], "out.mp4")

    def test_svt_av1_fixed_bitrate_has_no_maxrate(self) -> None:
        cmd = self.cmd(codec="av1", bitrate="1500k")
        self.assertEqual(cmd[cmd.index("-c:v") + 1], "libsvtav1")
        self.assertIn("-b:v", cmd)
        self.assertNotIn("-maxrate", cmd, "SVT-AV1 maxrate'i yalnızca CRF'de kabul eder")
        self.assertIn("-maxrate", self.cmd(codec="hevc", bitrate="1500k"))

    def test_probe_reports_rotation_angle(self) -> None:
        payload = ('{"streams": [{"index": 0, "codec_name": "h264", "codec_type": "video", "width": 1920,'
                   ' "height": 1080, "side_data_list": [{"rotation": 90}]}]}')
        with mock.patch("src.core.video_compressor.run_hidden", return_value=mock.Mock(stdout=payload)):
            streams = VideoCompressor("ffmpeg", "ffprobe").probe_streams("a.mp4")
        self.assertEqual((streams[0]["rotated"], streams[0]["rotation"]), (True, 90.0))


# --------------------------------------------------------------------------------------------- deneme döngüsü
class _FakeFfmpeg:
    """``_run`` yerine: komutun çıktı yoluna sırayla verilen boyutlarda dosya yazar, komutları saklar. Gerçek ffmpeg
    gibi önce %10'unu yazıp ilerleme bildirir (boyut bekçisi o an durdurabilir), sonra tamamlar."""

    def __init__(self, sizes):
        self.sizes = list(sizes)
        self.cmds: list[list[str]] = []

    def __call__(self, cmd, cancel_event, total, progress_cb):
        self.cmds.append(list(cmd))
        if cmd[-1] == os.devnull:
            if progress_cb:
                progress_cb(1.0)
            return "ok"
        size = self.sizes.pop(0) if self.sizes else 1000
        with open(cmd[-1], "wb") as handle:
            handle.write(b"v" * (size // 10))
        if progress_cb:
            progress_cb(0.1)
        if cancel_event is not None and cancel_event.is_set():
            return CANCELLED
        with open(cmd[-1], "wb") as handle:
            handle.write(b"v" * size)
        if progress_cb:
            progress_cb(1.0)
        return "ok"


def _passes(cmds):
    return ["crf" if "-crf" in c and "-pass" not in c else c[c.index("-pass") + 1] if "-pass" in c else "abr"
            for c in cmds]


class FitLoopTests(TempDirTestCase):
    STREAMS = [{"index": 0, "type": "video", "codec": "h264", "pix_fmt": "yuv420p", "width": 1280, "height": 720,
                "fps": 30.0, "rotated": False, "rotation": 0.0},
               {"index": 1, "type": "audio", "codec": "aac"}]

    def setUp(self) -> None:
        super().setUp()
        self.src = str(self.tmp / "film.mp4")
        with open(self.src, "wb") as handle:
            handle.write(b"s" * 2_000_000)
        self.vc = VideoCompressor("ffmpeg", "ffprobe")

    def run_fit(self, sizes, family="cpu", target=500_000, duration=10.0, codec="h264", bitrate=AUTO_BITRATE,
                cancel_event=None, **kw):
        fake = _FakeFfmpeg(sizes)
        progress = []
        with mock.patch.object(self.vc, "_run", fake), \
                mock.patch.object(self.vc, "duration", return_value=duration), \
                mock.patch.object(self.vc, "probe_streams", return_value=self.STREAMS), \
                mock.patch.object(self.vc, "effective_family", return_value=family), \
                mock.patch.object(self.vc, "decode_method", return_value=None), \
                mock.patch.object(vcm, "amf_h264_bframes", return_value=False), \
                mock.patch.object(vcm, "record_gpu_result"):
            result = self.vc.compress(self.src, str(self.tmp / "o" / "film.mp4"), family, codec, bitrate, 24,
                                      "slow", "128k", None, progress_cb=progress.append, target_bytes=target,
                                      cancel_event=cancel_event, **kw)
        return result, fake, progress

    def test_borderline_projection_does_not_stop_early(self) -> None:
        guard = vcm._SizeGuard(None, str(self.tmp / "g.mp4"), 1_000_000)
        (self.tmp / "g.mp4").write_bytes(b"v" * 250_000)
        guard.check(0.1)  # öngörü 2,5 MB: başta görülen aşırı öngörü payı içinde
        self.assertFalse(guard.tripped)
        (self.tmp / "g.mp4").write_bytes(b"v" * 500_000)
        guard.check(0.1)  # 5 MB: belirgin aşım
        self.assertTrue(guard.tripped)

    def test_quality_output_that_fits_is_kept(self) -> None:
        (ok, msg), fake, _ = self.run_fit([420_000])
        self.assertTrue(ok, msg)
        self.assertEqual(_passes(fake.cmds), ["crf"], "sınır yalnızca tavan: kalite çıktısı sığdı")
        self.assertIsNone(self.vc.last_fit)
        self.assertEqual(os.path.getsize(self.vc.last_output), 420_000)

    def test_quality_run_is_stopped_early_then_two_passes_fit(self) -> None:
        (ok, msg), fake, progress = self.run_fit([3_000_000, 400_000])  # %10'da öngörü 6 kat
        self.assertTrue(ok, msg)
        self.assertEqual(_passes(fake.cmds), ["crf", "1", "2"])
        self.assertTrue(self.vc.last_fit["two_pass"])
        self.assertEqual(self.vc.last_fit["attempts"], 1)
        self.assertLessEqual(os.path.getsize(self.vc.last_output), 500_000)
        self.assertEqual(progress[0], 0.1)
        self.assertTrue(all(b >= a - 1e-9 for a, b in zip(progress, progress[1:])), "çubuk geri gitmez")
        self.assertEqual(progress[-1], 1.0)
        logs = [c[c.index("-passlogfile") + 1] for c in fake.cmds[1:]]
        self.assertEqual(logs[0], logs[1])
        self.assertFalse(os.path.isdir(os.path.dirname(logs[0])), "iki geçiş günlüğü klasörü silinir")

    def test_overshoot_retries_with_lower_bitrate_and_reuses_first_pass(self) -> None:
        (ok, msg), fake, _ = self.run_fit([1_500_000, 600_000, 480_000])
        self.assertTrue(ok, msg)
        self.assertEqual(_passes(fake.cmds), ["crf", "1", "2", "2"], "düzeltmede 1. geçiş tekrarlanmaz")
        rates = [int(c[c.index("-b:v") + 1].rstrip("k")) for c in fake.cmds[2:]]
        self.assertLess(rates[1], rates[0] * 500_000 / 600_000)
        self.assertEqual(self.vc.last_fit["attempts"], 2)

    def test_gpu_single_pass_starts_lower(self) -> None:
        (ok, msg), fake, _ = self.run_fit([1_500_000, 450_000], family="nvenc")
        self.assertTrue(ok, msg)
        self.assertEqual(len(fake.cmds), 2)
        fit = fake.cmds[1]
        self.assertNotIn("-pass", fit)
        self.assertEqual(fit[fit.index("-c:v") + 1], "h264_nvenc")
        plan = ts.plan_video(500_000, 10.0, codec="h264", audio_streams=1, audio_kbps=128, width=1280,
                             height=720, src_fps=30.0)
        self.assertEqual(int(fit[fit.index("-b:v") + 1].rstrip("k")), int(plan.video_kbps * vcm.HW_SINGLE_PASS_GUESS))

    def test_fixed_bitrate_is_never_exceeded(self) -> None:
        (ok, msg), fake, _ = self.run_fit([3_000_000, 900_000], target=1_000_000, bitrate="300k", family="nvenc")
        self.assertTrue(ok, msg)
        fit = fake.cmds[-1]
        self.assertLessEqual(int(fit[fit.index("-b:v") + 1].rstrip("k")), 300)

    def test_gives_up_after_max_attempts(self) -> None:
        (ok, msg), fake, _ = self.run_fit([1_500_000] + [900_000] * 5, family="nvenc")
        self.assertFalse(ok)
        self.assertTrue(msg.startswith(vcm.TARGET_NOT_REACHED + ":"), msg)
        self.assertEqual(len(fake.cmds), 1 + ts.MAX_ATTEMPTS)
        self.assertFalse(os.path.exists(str(self.tmp / "o" / "film.mp4")), "sığmayan çıktı yazılmaz")

    def test_too_small_target_runs_nothing(self) -> None:
        (ok, msg), fake, _ = self.run_fit([], target=20_000, duration=600.0)
        self.assertFalse(ok)
        self.assertTrue(msg.startswith(vcm.TARGET_TOO_SMALL + ":"), msg)
        self.assertGreater(vcm.target_error_bytes(msg), 20_000)
        self.assertEqual(fake.cmds, [])

    def test_unknown_duration_fails_clearly(self) -> None:
        (ok, msg), fake, _ = self.run_fit([], duration=0.0)
        self.assertFalse(ok)
        self.assertEqual(msg, vcm.TARGET_NO_DURATION)
        self.assertEqual(fake.cmds, [])
        self.assertIn("could not be read", JobWorker({"lang": "en"})._video_error(msg))

    def test_source_under_target_is_compressed_normally(self) -> None:
        (ok, msg), fake, _ = self.run_fit([700_000], target=5_000_000)
        self.assertTrue(ok, msg)
        self.assertEqual(_passes(fake.cmds), ["crf"])
        self.assertIsNone(self.vc.last_fit)

    def test_edited_output_over_target_is_refitted(self) -> None:
        (ok, msg), fake, _ = self.run_fit([2_500_000, 400_000], target=2_100_000, remove_audio=True)
        self.assertTrue(ok, msg)
        self.assertEqual(_passes(fake.cmds), ["crf", "1", "2"], "sığmayan düzenlenmiş çıktı hedefe göre kodlanır")
        self.assertLessEqual(os.path.getsize(self.vc.last_output), 2_100_000)

    def test_stripping_metadata_never_copies_the_original(self) -> None:
        fake = _FakeFfmpeg([3_000_000])  # çıktı kaynaktan büyük
        with mock.patch.object(self.vc, "_run", fake), \
                mock.patch.object(self.vc, "duration", return_value=10.0), \
                mock.patch.object(self.vc, "probe_streams", return_value=self.STREAMS):
            ok, msg = self.vc.compress(self.src, str(self.tmp / "o" / "a.mp4"), "cpu", "h264", AUTO_BITRATE, 24,
                                       "slow", "128k", None, metadata="strip_gps")
        self.assertTrue(ok)
        self.assertNotIn("Orijinal korundu", msg, "orijinalin kopyası konumu taşırdı")
        with mock.patch.object(self.vc, "_run", _FakeFfmpeg([3_000_000])), \
                mock.patch.object(self.vc, "duration", return_value=10.0), \
                mock.patch.object(self.vc, "probe_streams", return_value=self.STREAMS):
            ok, msg = self.vc.compress(self.src, str(self.tmp / "o2" / "a.mp4"), "cpu", "h264", AUTO_BITRATE, 24,
                                       "slow", "128k", None, metadata="keep")
        self.assertIn("Orijinal korundu", msg, "koru: eski davranış")

    def test_user_cancel_during_quality_run_is_not_a_refit(self) -> None:
        import threading

        event = threading.Event()
        event.set()
        (ok, msg), fake, _ = self.run_fit([1_500_000], cancel_event=event)
        self.assertEqual((ok, msg), (False, CANCELLED))
        self.assertEqual(len(fake.cmds), 1)

    def test_cancel_between_attempts(self) -> None:
        import threading

        event = threading.Event()
        fake = _FakeFfmpeg([1_500_000, 900_000])

        def run(cmd, cancel_event, total, cb):
            result = fake(cmd, cancel_event, total, cb)
            if cmd[-1] != os.devnull and "-pass" in cmd:
                event.set()  # 2. geçiş bitti, hedef aşıldı; kullanıcı durdurdu
            return result

        with mock.patch.object(self.vc, "_run", run), \
                mock.patch.object(self.vc, "duration", return_value=10.0), \
                mock.patch.object(self.vc, "probe_streams", return_value=self.STREAMS):
            ok, msg = self.vc.compress(self.src, str(self.tmp / "o" / "a.mp4"), "cpu", "h264", AUTO_BITRATE, 24,
                                       "slow", "128k", None, cancel_event=event, target_bytes=500_000)
        self.assertEqual((ok, msg), (False, CANCELLED))


class JobMessageTests(unittest.TestCase):
    def test_target_errors_are_explained_in_the_ui_language(self) -> None:
        for lang, word in (("tr", "çok küçük"), ("en", "too small")):
            worker = JobWorker({"lang": lang, "target_bytes": 1_000_000})
            text = worker._video_error(f"{vcm.TARGET_TOO_SMALL}:2500000")
            self.assertIn(word, text)
            self.assertIn("1 MB", text)
            self.assertIn("2.5 MB", text)
            self.assertIn("1 MB", worker._video_error(f"{vcm.TARGET_NOT_REACHED}:1200000"))
            self.assertEqual(worker._video_error("x" * 300), "x" * 160)


# --------------------------------------------------------------------------------------------- gerçek ffmpeg
@unittest.skipUnless(READY, "ffmpeg/ffprobe (libx264) PATH'te yok")
class RealFitTests(TempDirTestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._dir = tempfile.TemporaryDirectory(prefix="mc_fit_")
        cls.clip = os.path.join(cls._dir.name, "klip.mp4")
        _make_clip(cls.clip, meta=(("location", "+41.0082+028.9784/"), ("creation_time", "2026-06-01T10:00:00Z"),
                                   ("title", "Tatil")))

    @classmethod
    def tearDownClass(cls) -> None:
        cls._dir.cleanup()

    def setUp(self) -> None:
        super().setUp()
        reset_probe_cache()
        self.addCleanup(reset_probe_cache)
        self.vc = VideoCompressor(FFMPEG, FFPROBE)

    def compress(self, name, **kw):
        args = dict(gpu_mode="cpu", codec="h264", bitrate=AUTO_BITRATE, crf=26, preset="veryfast",
                    audio_bitrate="128k", max_width=None)
        args.update(kw)
        return self.vc.compress(self.clip, str(self.tmp / name), **args)

    def test_cpu_h264_two_pass_fits_the_target(self) -> None:
        before = set(glob.glob(os.path.join(tempfile.gettempdir(), "mc2pass_*")))
        target = 250_000
        self.assertGreater(os.path.getsize(self.clip), target)
        ok, msg = self.compress("a.mp4", target_bytes=target)
        self.assertTrue(ok, msg)
        size = os.path.getsize(self.vc.last_output)
        self.assertLessEqual(size, target)
        self.assertGreater(size, target * 0.75, "hedef boşa harcanmaz")
        self.assertTrue(self.vc.last_fit["two_pass"])
        streams = _probe(self.vc.last_output)["streams"]
        self.assertEqual(sorted(s["codec_type"] for s in streams), ["audio", "video"])
        self.assertEqual(set(glob.glob(os.path.join(tempfile.gettempdir(), "mc2pass_*"))), before,
                         "iki geçiş günlükleri silinir")

    def test_limit_never_makes_a_video_larger(self) -> None:
        ok, msg = self.compress("q.mp4")
        self.assertTrue(ok, msg)
        quality = os.path.getsize(self.vc.last_output)
        source = os.path.getsize(self.clip)
        self.assertLess(quality, source)
        ok, msg = self.compress("c.mp4", target_bytes=(quality + source) // 2)
        self.assertTrue(ok, msg)
        self.assertIsNone(self.vc.last_fit, "kalite çıktısı sığdı: hedefe göre yeniden kodlanmaz")
        self.assertAlmostEqual(os.path.getsize(self.vc.last_output), quality, delta=quality * 0.02)

    def test_cpu_hevc_single_pass_fits(self) -> None:
        if " libx265 " not in ENCODERS:
            self.skipTest("libx265 yok")
        ok, msg = self.compress("h.mp4", codec="hevc", target_bytes=200_000)
        self.assertTrue(ok, msg)
        self.assertLessEqual(os.path.getsize(self.vc.last_output), 200_000)
        self.assertFalse(self.vc.last_fit["two_pass"])

    def test_svt_av1_with_fixed_bitrate_encodes(self) -> None:
        if " libsvtav1 " not in ENCODERS:
            self.skipTest("libsvtav1 yok")
        ok, msg = self.compress("av1.mp4", codec="av1", bitrate="300k", preset="faster")
        self.assertTrue(ok, msg)
        self.assertEqual(msg, "AV1 (CPU)")

    def test_low_target_lowers_resolution(self) -> None:
        ok, msg = self.compress("low.mp4", target_bytes=170_000)
        self.assertTrue(ok, msg)
        self.assertLessEqual(os.path.getsize(self.vc.last_output), 170_000)
        video = next(s for s in _probe(self.vc.last_output)["streams"] if s["codec_type"] == "video")
        self.assertLess(video["width"], 640)

    def test_impossible_target_fails_cleanly(self) -> None:
        ok, msg = self.compress("x.mp4", target_bytes=20_000)
        self.assertFalse(ok)
        self.assertTrue(msg.startswith(vcm.TARGET_TOO_SMALL + ":"), msg)
        self.assertEqual(os.listdir(self.tmp), [], "yarım dosya kalmaz")

    def test_metadata_policies_on_real_files(self) -> None:
        tags = {}
        for mode in ("keep", "strip_gps", "strip_all"):
            ok, msg = self.compress(f"{mode}.mp4", metadata=mode)
            self.assertTrue(ok, msg)
            tags[mode] = _probe(self.vc.last_output).get("format", {}).get("tags", {})
        self.assertEqual(tags["keep"].get("location"), "+41.0082+028.9784/")
        self.assertTrue(tags["keep"].get("creation_time", "").startswith("2026-06-01"), "çekim tarihi korunur")
        self.assertNotIn("location", tags["strip_gps"])
        self.assertNotIn("location-eng", tags["strip_gps"])
        self.assertTrue(tags["strip_gps"].get("creation_time", "").startswith("2026-06-01"))
        self.assertEqual(tags["strip_gps"].get("title"), "Tatil")
        for key in ("location", "creation_time", "title"):
            self.assertNotIn(key, tags["strip_all"])

    def test_gpu_encoders_fit_when_present(self) -> None:
        tried = 0
        for family, encoder in (("nvenc", "h264_nvenc"), ("amf", "h264_amf"), ("qsv", "h264_qsv")):
            if f" {encoder} " not in ENCODERS or not probe_encoder(FFMPEG, encoder):
                continue
            tried += 1
            with self.subTest(family=family):
                ok, msg = self.compress(f"{family}.mp4", gpu_mode=family, target_bytes=250_000)
                self.assertTrue(ok, msg)
                self.assertLessEqual(os.path.getsize(self.vc.last_output), 250_000)
        if not tried:
            self.skipTest("bu bilgisayarda çalışan GPU kodlayıcısı yok")


if __name__ == "__main__":
    unittest.main()
