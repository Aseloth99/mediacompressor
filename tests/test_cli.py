"""Komut satiri (--cli): arguman ayristirma, JSON satirlari, cikis kodlari, compress/probe/profiles/encoders.

Pencere acilmaz, QApplication olusturulmaz. Alt surec testleri `main.py --cli` girisini borulu stdout ile calistirir ve
CLI dalinda PyQt6.QtWidgets / QtGui yuklenmedigini, Katilimsiz kurulum / guncelleme / tek kopya modullerine
dokunulmadigini dogrular. Gercek ffmpeg testleri PATH'te ffmpeg yoksa atlanir.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, os.path.dirname(__file__))
from _support import ROOT, TempDirTestCase, make_image  # noqa: E402

from src import cli  # noqa: E402
from src.core import job_manager, profiles  # noqa: E402
from src.utils import cli_io  # noqa: E402
from src.utils.cli_io import Command, CliUsageError, ListWriter, Option, parse_args  # noqa: E402

FFMPEG = shutil.which("ffmpeg")
FFPROBE = shutil.which("ffprobe")
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def run_cli(*argv: str) -> tuple[int, list[dict]]:
    writer = ListWriter()
    code = cli.main(list(argv), writer=writer)
    return code, writer.lines


def final(lines: list[dict]) -> dict:
    return lines[-1]


def _cmd(**kw) -> Command:
    options = [
        Option("--mode", "m", "NAME", ("a", "b"), "a"),
        Option("--count", "c", "N", convert=lambda s: cli._int_in(s, 1, 9)),
        Option("--flag", "f"),
    ]
    base = dict(name="demo", summary="s", handler=lambda ctx: {}, arguments="<x>...", min_args=1, max_args=None,
                options=options)
    base.update(kw)
    return Command(**base)


# --------------------------------------------------------------------------------------------- ayristirma
class ParseArgsTests(unittest.TestCase):
    def test_options_before_and_after_positionals_and_inline_values(self):
        p = parse_args(_cmd(), ["--mode", "B", "x", "--count=3", "y", "--flag"])
        self.assertEqual(p.args, ["x", "y"])
        self.assertEqual(p.opts, {"mode": "b", "count": 3, "flag": True})

    def test_defaults_when_options_are_missing(self):
        p = parse_args(_cmd(), ["x"])
        self.assertEqual(p.opts, {"mode": "a", "count": None, "flag": False})

    def test_double_dash_ends_options(self):
        p = parse_args(_cmd(), ["--", "--mode", "-x.jpg"])
        self.assertEqual(p.args, ["--mode", "-x.jpg"])

    def test_last_repeated_option_wins(self):
        self.assertEqual(parse_args(_cmd(), ["x", "--count", "2", "--count", "5"]).opts["count"], 5)

    def test_errors_have_codes_and_exit_code_two(self):
        cases = {
            "unknown_option": ["x", "--nope"],
            "missing_value": ["x", "--count"],
            "invalid_value": ["x", "--mode", "c"],
            "missing_argument": [],
        }
        for code, tokens in cases.items():
            with self.subTest(code=code), self.assertRaises(CliUsageError) as caught:
                parse_args(_cmd(), tokens)
            self.assertEqual(caught.exception.code, code)
            self.assertEqual(caught.exception.exit_code, 2)
        with self.assertRaises(CliUsageError) as caught:
            parse_args(_cmd(), ["x", "--count", "0"])
        self.assertEqual(caught.exception.code, "invalid_value")
        self.assertIn("--count", caught.exception.message)
        with self.assertRaises(CliUsageError) as caught:
            parse_args(_cmd(), ["x", "--flag=yes"])
        self.assertEqual(caught.exception.code, "invalid_value")

    def test_empty_option_value_is_missing_not_the_default(self):
        for tokens in (["x", "--mode="], ["x", "--mode", ""], ["x", "--count", "  "], ["x", "--result="],
                       ["x", "--out", ""]):
            with self.subTest(tokens=tokens), self.assertRaises(CliUsageError) as caught:
                parse_args(_cmd(), tokens)
            self.assertEqual((caught.exception.code, caught.exception.exit_code), ("missing_value", 2))

    def test_option_value_that_looks_like_an_option_is_missing(self):
        with self.assertRaises(CliUsageError) as caught:
            parse_args(_cmd(), ["x", "--count", "--flag"])
        self.assertEqual(caught.exception.code, "missing_value")

    def test_argument_count_limits(self):
        with self.assertRaises(CliUsageError) as caught:
            parse_args(_cmd(max_args=1), ["x", "y"])
        self.assertEqual(caught.exception.code, "too_many_arguments")
        with self.assertRaises(CliUsageError) as caught:
            parse_args(_cmd(min_args=0, max_args=0), ["x"])
        self.assertEqual(caught.exception.code, "too_many_arguments")

    def test_extra_arguments_are_counted_never_echoed(self):
        """Fazla argüman yanlış yere yazılmış bir parola olabilir: hata iletisinde yalnızca sayısı geçer."""
        for command, tokens, count in ((_cmd(max_args=1), ["x", "Gizli!Parola"], 2),
                                       (_cmd(min_args=0, max_args=0, arguments=""), ["Gizli!Parola", "y", "z"], 3)):
            with self.subTest(tokens=tokens), self.assertRaises(CliUsageError) as caught:
                parse_args(command, tokens)
            self.assertEqual(caught.exception.code, "too_many_arguments")
            self.assertNotIn("Gizli", caught.exception.message)
            self.assertIn(f"(got {count})", caught.exception.message)

    def test_result_option_and_out_alias(self):
        p = parse_args(_cmd(), ["x", "--result", "r.json"])
        self.assertEqual(p.result_path, "r.json")
        self.assertEqual(parse_args(_cmd(), ["x", "--out=o.json"]).result_path, "o.json", "--out = --result here")
        own_out = _cmd(options=[Option("--out", "folder", "FOLDER")])
        p = parse_args(own_out, ["x", "--out", "D"])
        self.assertEqual((p.opts["out"], p.result_path), ("D", None), "a command's own --out wins")

    def test_help_flag(self):
        self.assertTrue(parse_args(_cmd(), ["--help"]).want_help)
        self.assertTrue(parse_args(_cmd(), ["-h"]).want_help)


class ValueConversionTests(unittest.TestCase):
    def test_video_res(self):
        self.assertEqual(cli._video_res("1080P"), ("1080p", 1920))
        self.assertEqual(cli._video_res("720p"), ("720p", 1280))
        self.assertEqual(cli._video_res("original"), ("original", None))
        self.assertEqual(cli._video_res("1600px"), ("1600", 1600))
        for bad in ("huge", "8", "99999", "-5", "239", "7681"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                cli._video_res(bad)

    def test_odd_video_width_is_rounded_down_to_even_like_the_window(self):
        # 4:2:0 videoda genislik cift olmali; pencere 1285 -> 1284 yapar (main_window._on_video_res_activated)
        self.assertEqual(cli._video_res("1285"), ("1284", 1284))
        self.assertEqual(cli._video_res("241px"), ("240", 240))
        self.assertEqual(cli._video_res("240"), ("240", 240))
        self.assertEqual(cli._video_res("7680"), ("7680", 7680))

    def test_image_res(self):
        self.assertEqual(cli._image_res("2400"), ("2400", 2400))
        self.assertEqual(cli._image_res("3840px"), ("3840", 3840))
        self.assertEqual(cli._image_res("Orijinal"), ("original", None))
        self.assertEqual(cli._image_res("1000"), ("1000", 1000))
        self.assertEqual(cli._image_res("1001"), ("1001", 1001), "photos need no even size")
        self.assertEqual((cli._image_res("100"), cli._image_res("10000")), (("100", 100), ("10000", 10000)))
        for bad in ("big", "99", "10001"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                cli._image_res(bad)

    def test_quality_and_crf(self):
        self.assertIsNone(cli._image_quality("AUTO"))
        self.assertEqual(cli._image_quality("70"), 70)
        self.assertEqual(cli._crf("0"), 0)
        self.assertEqual(cli._crf("51"), 51)
        for fn, bad in ((cli._image_quality, "0"), (cli._image_quality, "101"), (cli._crf, "52"), (cli._crf, "x")):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                fn(bad)


# --------------------------------------------------------------------------------------------- JSON sekli
class ResultShapeTests(TempDirTestCase):
    def assertSingleResult(self, lines: list[dict]) -> dict:
        results = [line for line in lines if "ok" in line]
        self.assertEqual(len(results), 1, lines)
        self.assertIs(lines[-1], results[0], "the result is the last line")
        for line in lines[:-1]:
            self.assertEqual(line.get("event"), "progress", line)
        return results[0]

    def test_version(self):
        code, lines = run_cli("version")
        self.assertEqual(code, 0)
        self.assertEqual(lines, [{"ok": True, "command": "version", "app": "MediaCompressor",
                                  "version": cli.VERSION}])
        self.assertEqual(run_cli("--version")[1][0]["version"], cli.VERSION)

    def test_help_describes_every_command_option_and_example(self):
        code, lines = run_cli("help")
        self.assertEqual(code, 0)
        info = self.assertSingleResult(lines)
        self.assertEqual(info["command"], "help")
        self.assertEqual(set(info["exit_codes"]), {"0", "1", "2"})
        names = [c["name"] for c in info["commands"]]
        self.assertEqual(names, ["compress", "probe", "profiles", "encoders", "help", "version"])
        for command in info["commands"]:
            self.assertTrue(command["summary"])
            self.assertTrue(command["examples"], command["name"])
            for opt in command["options"]:
                self.assertTrue(opt["name"].startswith("--"))
                self.assertTrue(opt["help"])
        compress = info["commands"][0]
        options = {o["name"]: o for o in compress["options"]}
        self.assertEqual(
            set(options),
            {"--profile", "--out", "--codec", "--crf", "--res", "--image-res", "--image-quality", "--gpu",
             "--remove-audio", "--subfolders", "--target-size", "--image-format", "--metadata"},
        )
        self.assertEqual(options["--profile"]["choices"], ["balanced", "fast", "quality"])
        self.assertEqual(options["--gpu"]["choices"][:5], ["auto", "cpu", "nvenc", "amf", "qsv"])
        self.assertNotIn("value", options["--subfolders"], "a flag takes no value")
        self.assertIn("--result", [o["name"] for o in info["global_options"]])
        self.assertTrue(info["syntax"].startswith("MediaCompressor.exe --cli"))

    def test_help_for_one_command(self):
        for argv in (("help", "probe"), ("probe", "--help")):
            code, lines = run_cli(*argv)
            self.assertEqual(code, 0)
            self.assertEqual([c["name"] for c in final(lines)["commands"]], ["probe"])
        code, lines = run_cli("help", "nope")
        self.assertEqual((code, final(lines)["error"]["code"]), (2, "unknown_command"))

    def test_errors_are_one_json_line_with_exit_code(self):
        cases = [
            ((), 2, "missing_command"),
            (("bogus",), 2, "unknown_command"),
            (("version", "x"), 2, "too_many_arguments"),
            (("compress",), 2, "missing_argument"),
            (("compress", "x", "--frobnicate"), 2, "unknown_option"),
            (("compress", "x", "--codec", "vp9"), 2, "invalid_value"),
            (("probe", str(self.tmp / "missing.mp4")), 2, "path_not_found"),
            (("probe", str(self.tmp)), 2, "invalid_value"),
        ]
        for argv, exit_code, error in cases:
            with self.subTest(argv=argv):
                code, lines = run_cli(*argv)
                result = self.assertSingleResult(lines)
                self.assertEqual(code, exit_code)
                self.assertIs(result["ok"], False)
                self.assertEqual(result["error"]["code"], error)
                self.assertTrue(result["error"]["message"])

    def test_result_file_holds_the_same_object(self):
        target = self.tmp / "r.json"
        code, lines = run_cli("version", "--result", str(target))
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(target.read_text(encoding="utf-8")), final(lines))
        self.assertEqual([p.name for p in self.tmp.iterdir()], ["r.json"], "no temp file left behind")
        code, lines = run_cli("profiles", "--out", str(self.tmp / "p.json"))
        self.assertEqual(code, 0)
        self.assertEqual(json.loads((self.tmp / "p.json").read_text(encoding="utf-8")), final(lines))

    def test_result_file_is_written_for_failures_too(self):
        target = self.tmp / "fail.json"
        code, lines = run_cli("probe", str(self.tmp / "nope.mp4"), "--result", str(target))
        self.assertEqual(code, 2)
        self.assertEqual(json.loads(target.read_text(encoding="utf-8"))["error"]["code"], "path_not_found")

    def test_bad_result_path_is_a_usage_error(self):
        code, lines = run_cli("version", "--result", str(self.tmp / "no" / "such" / "r.json"))
        self.assertEqual((code, final(lines)["error"]["code"]), (2, "invalid_value"))
        code, lines = run_cli("version", "--result", str(self.tmp))
        self.assertEqual((code, final(lines)["error"]["code"]), (2, "invalid_value"))

    def test_unexpected_exception_becomes_internal_error(self):
        with mock.patch.object(cli, "_profiles", side_effect=RuntimeError("boom")), \
                mock.patch.object(cli, "_log_internal_error") as logged:
            code, lines = run_cli("profiles")
        self.assertEqual(code, 1)
        self.assertEqual(final(lines)["error"], {"code": "internal_error", "message": "RuntimeError: boom"})
        logged.assert_called_once()

    @unittest.skipUnless(hasattr(__import__("signal"), "SIGBREAK"), "Windows only")
    def test_ctrl_break_cancels_with_a_result_line(self):
        import signal

        before = signal.getsignal(signal.SIGBREAK)

        def interrupted(ctx):
            signal.raise_signal(signal.SIGBREAK)
            time.sleep(5)
            return {"never": True}

        with mock.patch.object(cli, "_profiles", side_effect=interrupted):
            code, lines = run_cli("profiles")
        self.assertEqual((code, final(lines)["error"]["code"]), (1, "cancelled"))
        self.assertIs(signal.getsignal(signal.SIGBREAK), before, "the previous handler is restored")

    def _run_with_launcher(self, image_path: str, started_before: bool = True) -> tuple[int, list[dict], float]:
        """Tek dosya exe benzetimi: ust surec (baslatici) 0.2 sn sonra biter."""

        class FakeK32:
            def WaitForSingleObject(self, handle, ms):
                time.sleep(0.2)
                return 0

            def CloseHandle(self, handle):
                return True

        class FakeApi:
            k32 = FakeK32()

            def parent_map(self):
                return {os.getpid(): 4242}

            def open_process(self, pid):
                return 7

            def image_path(self, handle):
                return image_path

            def started_before(self, older, newer):
                return started_before

        def slow(ctx):
            for _ in range(30):
                time.sleep(0.1)
            return {"finished": True}

        t0 = time.time()
        with mock.patch.object(sys, "frozen", True, create=True), mock.patch.object(cli_io, "_Win32", FakeApi), \
                mock.patch.object(cli, "_profiles", side_effect=slow):
            code, lines = run_cli("profiles")
        return code, lines, time.time() - t0

    @unittest.skipUnless(sys.platform == "win32", "Windows only")
    def test_killed_onefile_launcher_cancels_the_run(self):
        with mock.patch.object(cli_io, "_remove_extraction_dir_after_exit") as cleanup:
            code, lines, elapsed = self._run_with_launcher(sys.executable)
        self.assertEqual((code, final(lines)["error"]["code"]), (1, "cancelled"))
        self.assertLess(elapsed, 2.5)
        cleanup.assert_called_once_with()

    @unittest.skipUnless(sys.platform == "win32", "Windows only")
    def test_killed_launcher_leaves_no_extraction_folder(self):
        folder = self.tmp / "_MEI4242"
        (folder / "PyQt6").mkdir(parents=True)
        (folder / "PyQt6" / "x.dll").write_bytes(b"x")
        with mock.patch.object(sys, "_MEIPASS", str(folder), create=True):
            cli_io._remove_extraction_dir_after_exit()
        deadline = time.time() + 15
        while folder.exists() and time.time() < deadline:
            time.sleep(0.2)
        self.assertFalse(folder.exists())

    def test_extraction_cleanup_only_touches_a_meipass_folder(self):
        other = self.tmp / "data"
        other.mkdir()
        with mock.patch.object(sys, "_MEIPASS", str(other), create=True), \
                mock.patch("subprocess.Popen", side_effect=AssertionError("must not run")):
            cli_io._remove_extraction_dir_after_exit()
        with mock.patch.object(cli_io, "_remove_extraction_dir_after_exit") as cleanup:
            run_cli("version")
        cleanup.assert_not_called()

    @unittest.skipUnless(sys.platform == "win32", "Windows only")
    def test_other_parent_processes_are_not_watched(self):
        code, lines, _ = self._run_with_launcher(os.path.join(os.environ.get("SystemRoot", "C:\\Windows"),
                                                              "explorer.exe"))
        self.assertEqual((code, final(lines)), (0, {"ok": True, "command": "profiles", "finished": True}))

    def test_stray_print_does_not_reach_the_json_stream(self):
        saved = sys.stdout
        seen = []

        def noisy(ctx):
            print("stray text")
            seen.append(sys.stdout)
            return {"x": 1}

        with mock.patch.object(cli, "_profiles", side_effect=noisy), mock.patch("sys.stderr") as fake_err:
            code, lines = run_cli("profiles")
        self.assertEqual((code, lines), (0, [{"ok": True, "command": "profiles", "x": 1}]))
        self.assertIs(seen[0], fake_err, "print goes to stderr while a command runs")
        self.assertIs(sys.stdout, saved, "stdout is restored afterwards")

    def test_profiles_match_the_shared_table(self):
        code, lines = run_cli("profiles")
        self.assertEqual(code, 0)
        rows = {row["name"]: row for row in final(lines)["profiles"]}
        self.assertEqual(list(rows), ["balanced", "fast", "quality"])
        for name, row in rows.items():
            spec = profiles.PROFILES[name]
            self.assertEqual(row["codec"], spec["codec"])
            self.assertEqual(row["crf"], spec["crf"])
            self.assertEqual(row["audio_bitrate"], spec["audio"])
            self.assertEqual(row["image_quality_fixed"], spec["image_quality"])
            self.assertEqual(row["video_max_width"], profiles.parse_video_res(spec["video_res"]))
            self.assertEqual(row["image_max_size"], profiles.parse_image_res(spec["image_res"]))
        self.assertTrue(rows["balanced"]["default"])
        self.assertEqual((rows["quality"]["res"], rows["quality"]["video_max_width"]), ("original", None))
        self.assertEqual(rows["fast"]["image_res"], "1920")

    def test_window_uses_the_same_profile_table(self):
        from src.gui import main_window

        self.assertIs(main_window.PROFILES, profiles.PROFILES)
        self.assertIs(main_window.VIDEO_RES, profiles.VIDEO_RES)
        self.assertIs(main_window.IMAGE_RES, profiles.IMAGE_RES)


# ------------------------------------------------------------------------------------ compress (gercek JobWorker)
class CompressImagesTests(TempDirTestCase):
    """Yalnizca resimler: ffmpeg gerekmez; pencerenin is kuyrugu (JobWorker) gercekten calisir."""

    def setUp(self):
        super().setUp()
        self.src = self.tmp / "in"
        self.out = self.tmp / "out"
        make_image(self.src / "a.jpg", size=(400, 300), quality=98)
        make_image(self.src / "b.png", size=(200, 150), fmt="PNG")
        make_image(self.src / "sub" / "c.jpg", size=(3000, 1000), quality=98)

    def test_folder_compress_reports_progress_files_and_totals(self):
        code, lines = run_cli("compress", str(self.src), "--out", str(self.out))
        self.assertEqual(code, 0, lines[-1])
        result = final(lines)
        self.assertEqual(result["output_dir"], str(self.out))
        stages = [line["stage"] for line in lines[:-1]]
        self.assertEqual(stages[0], "start")
        self.assertEqual(stages.count("file_start"), 2)
        self.assertEqual(stages.count("file_done"), 2)
        self.assertNotIn("prepare", stages, "no GPU detection without videos")
        files = result["files"]
        self.assertEqual([Path(f["input"]).name for f in files], ["a.jpg", "b.png"], "no subfolders by default")
        for f in files:
            self.assertEqual(f["status"], "ok")
            self.assertEqual(f["kind"], "image")
            self.assertTrue(os.path.isfile(f["output"]), f)
            self.assertEqual(f["output_bytes"], os.path.getsize(f["output"]))
            self.assertEqual(f["input_bytes"], os.path.getsize(f["input"]))
            self.assertAlmostEqual(f["ratio"], f["output_bytes"] / f["input_bytes"], places=3)
        self.assertEqual(Path(files[1]["output"]).suffix, ".jpg", "an opaque PNG becomes a JPEG, as in the window")
        totals = result["totals"]
        self.assertEqual((totals["files"], totals["ok"], totals["skipped"], totals["failed"]), (2, 2, 0, 0))
        self.assertEqual(totals["input_bytes"], sum(f["input_bytes"] for f in files))
        self.assertEqual(totals["saved_bytes"], totals["input_bytes"] - totals["output_bytes"])
        done = [line for line in lines if line.get("stage") == "file_done"]
        self.assertEqual(done[-1]["overall_percent"], 100.0)
        self.assertEqual(done[-1]["overall_eta_seconds"], 0)
        self.assertEqual({d["index"] for d in done}, {1, 2})

    def test_subfolders_keep_the_layout_and_image_res_limits_the_size(self):
        code, lines = run_cli("compress", str(self.src), "--subfolders", "--image-res", "1920", "--out", str(self.out))
        self.assertEqual(code, 0, lines[-1])
        out_c = self.out / "sub" / "c.jpg"
        self.assertTrue(out_c.is_file())
        from PIL import Image

        with Image.open(out_c) as img:
            self.assertEqual(img.size, (1920, 640))
        self.assertEqual(final(lines)["settings"]["image_max_size"], 1920)

    def test_second_run_skips_existing_outputs(self):
        run_cli("compress", str(self.src), "--out", str(self.out))
        code, lines = run_cli("compress", str(self.src), "--out", str(self.out))
        self.assertEqual(code, 0)
        files = final(lines)["files"]
        self.assertEqual([f["status"] for f in files], ["skipped", "skipped"])
        self.assertEqual({f["reason"] for f in files}, {"output_exists"})
        self.assertTrue(all(os.path.isfile(f["output"]) for f in files))
        self.assertEqual(final(lines)["totals"]["skipped"], 2)

    def test_unsupported_file_is_listed_as_skipped(self):
        note = self.src / "note.txt"
        note.write_text("x", encoding="utf-8")
        code, lines = run_cli("compress", str(self.src / "a.jpg"), str(note), "--out", str(self.out))
        self.assertEqual(code, 0)
        files = final(lines)["files"]
        self.assertEqual([(Path(f["input"]).name, f["status"]) for f in files],
                         [("a.jpg", "ok"), ("note.txt", "skipped")])
        self.assertEqual(files[1]["reason"], "unsupported_type")

    def test_no_supported_files_is_a_job_error(self):
        note = self.tmp / "only.txt"
        note.write_text("x", encoding="utf-8")
        code, lines = run_cli("compress", str(note), "--out", str(self.out))
        self.assertEqual((code, final(lines)["error"]["code"]), (1, "no_files"))
        self.assertFalse(self.out.exists(), "nothing is created")

    def test_failed_file_makes_the_job_fail_but_keeps_the_details(self):
        (self.src / "broken.jpg").write_bytes(b"\xff\xd8\xff\xe0 not really a jpeg")
        code, lines = run_cli("compress", str(self.src), "--out", str(self.out))
        self.assertEqual(code, 1)
        result = final(lines)
        self.assertEqual(result["error"]["code"], "files_failed")
        by_name = {Path(f["input"]).name: f for f in result["files"]}
        self.assertEqual(by_name["broken.jpg"]["status"], "failed")
        self.assertTrue(by_name["broken.jpg"]["error"])
        self.assertEqual(by_name["a.jpg"]["status"], "ok")
        self.assertEqual(result["totals"]["failed"], 1)

    def test_paths_are_checked_before_anything_runs(self):
        code, lines = run_cli("compress", str(self.src), str(self.tmp / "missing"), "--out", str(self.out))
        self.assertEqual((code, final(lines)["error"]["code"]), (2, "path_not_found"))
        blocker = self.tmp / "file.txt"
        blocker.write_text("x", encoding="utf-8")
        code, lines = run_cli("compress", str(self.src), "--out", str(blocker))
        self.assertEqual((code, final(lines)["error"]["code"]), (2, "invalid_value"))
        self.assertFalse(self.out.exists())

    def test_relative_paths_use_the_current_folder(self):
        cwd = os.getcwd()
        os.chdir(self.tmp)
        self.addCleanup(os.chdir, cwd)
        code, lines = run_cli("compress", "in/a.jpg", "--out", "rel_out")
        self.assertEqual(code, 0, lines[-1])
        self.assertTrue((self.tmp / "rel_out" / "a.jpg").is_file())
        self.assertEqual(final(lines)["output_dir"], str(self.tmp / "rel_out"))

    def test_default_output_folder_is_the_windows_default(self):
        with mock.patch.object(cli, "_default_output_dir", return_value=str(self.tmp / "desk" / "compressed")):
            code, lines = run_cli("compress", str(self.src / "a.jpg"))
        self.assertEqual(code, 0)
        self.assertTrue((self.tmp / "desk" / "compressed" / "a.jpg").is_file())

    def test_output_folder_equal_to_a_source_folder_is_a_usage_error(self):
        # Eskiden her cikti kendi kaynagina dusup "zaten var" diye atlaniyor, is ok:true / 0 ile bitiyordu
        variants = [
            (str(self.src), str(self.src)),
            (str(self.src / "a.jpg"), str(self.src)),
            (str(self.src / "sub" / "c.jpg"), str(self.src / "sub") + os.sep),
        ]
        if sys.platform == "win32":
            variants.append((str(self.src), str(self.src).upper()))
        for source, out in variants:
            with self.subTest(source=source, out=out):
                before = sorted(p.name for p in self.src.rglob("*"))
                code, lines = run_cli("compress", source, "--out", out)
                self.assertEqual((code, final(lines)["error"]["code"]), (2, "output_is_input"), final(lines))
                self.assertEqual([line for line in lines if "event" in line], [], "nothing ran")
                self.assertEqual(sorted(p.name for p in self.src.rglob("*")), before)

    def test_output_folder_inside_a_source_folder_is_still_allowed(self):
        code, lines = run_cli("compress", str(self.src), "--out", str(self.src / "small"))
        self.assertEqual(code, 0, final(lines))
        self.assertEqual(final(lines)["totals"]["ok"], 2)

    def test_empty_out_is_a_usage_error_not_the_default_folder(self):
        with mock.patch.object(cli, "_default_output_dir", side_effect=AssertionError("default used")):
            for extra in (["--out", ""], ["--out="]):
                with self.subTest(extra=extra):
                    code, lines = run_cli("compress", str(self.src), *extra)
                    self.assertEqual((code, final(lines)["error"]["code"]), (2, "missing_value"))

    def test_a_source_folder_named_like_the_output_folder_is_explained(self):
        named = self.tmp / "compressed"
        make_image(named / "p.jpg")
        code, lines = run_cli("compress", str(named), "--out", str(self.out))
        result = final(lines)
        self.assertEqual((code, result["error"]["code"]), (1, "no_files"))
        self.assertIn("named 'compressed'", result["error"]["message"])
        self.assertEqual(len(result["warnings"]), 1)
        # dosyanin kendisi verilirse sikistirilir; klasorle birlikte baska bir kaynak varsa uyari sonucta kalir
        code, lines = run_cli("compress", str(named), str(self.src / "a.jpg"), "--out", str(self.out))
        self.assertEqual(code, 0, final(lines))
        self.assertIn("named 'compressed'", final(lines)["warnings"][0])

    def test_same_output_names_get_distinct_files(self):
        # a.png (opak -> JPEG) a.jpg'nin ciktisina dusuyordu; paralel islenen iki gorselden sonuncusu kazaniyordu
        src = self.tmp / "same"
        make_image(src / "a.jpg", size=(400, 300), quality=98)
        make_image(src / "a.png", size=(120, 90), fmt="PNG")
        code, lines = run_cli("compress", str(src), "--out", str(self.out))
        self.assertEqual(code, 0, final(lines))
        outputs = {Path(f["input"]).name: Path(f["output"]).name for f in final(lines)["files"]}
        self.assertEqual(outputs, {"a.jpg": "a.jpg", "a.png": "a (png).jpg"})
        from PIL import Image

        with Image.open(self.out / "a.jpg") as img_a, Image.open(self.out / "a (png).jpg") as img_png:
            self.assertEqual((img_a.size, img_png.size), ((400, 300), (120, 90)), "each output is its own source")
        code, lines = run_cli("compress", str(src), "--out", str(self.out))
        self.assertEqual({(f["status"], f.get("reason")) for f in final(lines)["files"]}, {("skipped", "output_exists")},
                         "a second run picks the same names and skips both")


class _RecordingWorker(job_manager.JobWorker):
    """Gercek JobWorker; is yerine ayarlari kaydeder, dosyalari "zaten var" diye bildirir (iptalde hic bildirmez)."""

    seen: list = []
    finish = {"cancelled": False}

    def run(self):
        type(self).seen.append(dict(self.settings))
        if not type(self).finish.get("cancelled"):
            for src in self.settings["sources"]:
                self.file_started.emit(src)
                self.file_done.emit(src, "skip", {"reason": "exists", "path": src})
        self.finished_job.emit(dict(type(self).finish))


class _FakeManager:
    def __init__(self, path="C:/ff/ffmpeg.exe"):
        self.ffmpeg_path = path
        self.ffprobe_path = path and path.replace("ffmpeg", "ffprobe")


class CompressSettingsTests(TempDirTestCase):
    """Komut satiri secenekleri -> pencerenin JobWorker ayarlari (ayni anahtarlar)."""

    def setUp(self):
        super().setUp()
        _RecordingWorker.seen = []
        _RecordingWorker.finish = {"cancelled": False}
        self.image = make_image(self.tmp / "p.jpg")
        self.video = self.tmp / "v.mp4"
        self.video.write_bytes(b"\0" * 100)
        patcher = mock.patch.object(job_manager, "JobWorker", _RecordingWorker)
        patcher.start()
        self.addCleanup(patcher.stop)

    def settings_for(self, *extra, files=None) -> tuple[dict, dict]:
        detector = mock.Mock()
        detector.return_value.detect.return_value.resolve_mode.side_effect = (
            lambda choice: "nvenc" if choice != "cpu" else "cpu"
        )
        with mock.patch.object(cli, "_find_ffmpeg", return_value=_FakeManager()), \
                mock.patch("src.core.gpu_detector.GpuDetector", detector):
            code, lines = run_cli("compress", *map(str, files or [self.image]), "--out", str(self.tmp / "o"), *extra)
        self.assertEqual(code, 0, lines[-1])
        return _RecordingWorker.seen[-1], final(lines)

    def test_default_profile_matches_the_window_defaults(self):
        s, result = self.settings_for()
        self.assertEqual(
            {k: s[k] for k in ("codec", "bitrate", "crf", "preset", "audio_bitrate", "video_res", "image_res",
                               "image_quality", "fps", "remove_audio", "scan_subfolders", "file_type", "keep_order")},
            {"codec": "h264", "bitrate": "auto", "crf": 24, "preset": "slow", "audio_bitrate": "128k",
             "video_res": 1920, "image_res": 2400, "image_quality": None, "fps": None, "remove_audio": False,
             "scan_subfolders": False, "file_type": "all", "keep_order": True},
        )
        self.assertEqual(s["overrides"], {})
        self.assertEqual(s["sources"], [str(self.image)])
        self.assertEqual(result["settings"]["profile"], "balanced")

    def test_profiles(self):
        s, _ = self.settings_for("--profile", "quality")
        self.assertEqual((s["crf"], s["video_res"], s["image_res"], s["audio_bitrate"]), (20, None, 3840, "192k"))
        s, _ = self.settings_for("--profile", "FAST")
        self.assertEqual((s["crf"], s["video_res"], s["image_res"]), (26, 1920, 1920))

    def test_options_override_the_profile(self):
        s, result = self.settings_for(
            "--profile", "fast", "--codec", "hevc", "--crf", "30", "--res", "720p", "--image-res", "original",
            "--image-quality", "70", "--remove-audio", "--subfolders",
        )
        self.assertEqual(
            (s["codec"], s["crf"], s["video_res"], s["image_res"], s["image_quality"], s["remove_audio"],
             s["scan_subfolders"]),
            ("hevc", 30, 1280, None, 70, True, True),
        )
        self.assertEqual(result["settings"]["res"], "720p")
        self.assertEqual(result["settings"]["image_res"], "original")
        s, _ = self.settings_for("--res", "1600px")
        self.assertEqual(s["video_res"], 1600)

    def test_odd_res_reaches_the_worker_rounded_and_is_echoed(self):
        s, result = self.settings_for("--res", "1285")
        self.assertEqual(s["video_res"], 1284)
        self.assertEqual((result["settings"]["res"], result["settings"]["video_max_width"]), ("1284", 1284))

    def test_gpu_choice_is_resolved_like_the_window(self):
        s, result = self.settings_for(files=[self.video])
        self.assertEqual(s["gpu_mode"], "nvenc")
        self.assertEqual(s["ffmpeg_path"], "C:/ff/ffmpeg.exe")
        self.assertEqual(result["settings"]["gpu_family"], "nvenc")
        s, result = self.settings_for("--gpu", "cpu", files=[self.video])
        self.assertEqual(s["gpu_mode"], "cpu")
        s, result = self.settings_for("--gpu", "qsv", files=[self.video])
        self.assertEqual(s["gpu_mode"], "nvenc")
        self.assertIn("qsv", result["warnings"][0])

    def test_images_only_need_no_ffmpeg_or_gpu_detection(self):
        with mock.patch.object(cli, "_find_ffmpeg", side_effect=AssertionError("not needed")):
            code, lines = run_cli("compress", str(self.image), "--out", str(self.tmp / "o"))
        self.assertEqual(code, 0)
        self.assertEqual(_RecordingWorker.seen[-1]["gpu_mode"], "cpu")
        self.assertIsNone(_RecordingWorker.seen[-1]["ffmpeg_path"])

    def test_videos_without_ffmpeg_fail_before_starting(self):
        with mock.patch.object(cli, "_find_ffmpeg", return_value=_FakeManager(None)):
            code, lines = run_cli("compress", str(self.video), str(self.image), "--out", str(self.tmp / "o"))
        self.assertEqual((code, final(lines)["error"]["code"]), (1, "ffmpeg_missing"))
        self.assertEqual(_RecordingWorker.seen, [], "the job never started")
        self.assertFalse((self.tmp / "o").exists())

    def test_cancelled_job_is_a_job_error(self):
        _RecordingWorker.finish = {"cancelled": True}
        code, lines = run_cli("compress", str(self.image), "--out", str(self.tmp / "o"))
        self.assertEqual((code, final(lines)["error"]["code"]), (1, "cancelled"))
        self.assertEqual(final(lines)["files"][0]["status"], "cancelled")

    def test_a_file_the_worker_never_reported_counts_as_failed(self):
        class Silent(job_manager.JobWorker):
            def run(self):  # JobWorker.run'daki beklenmeyen hata yolu: dosya bildirilmeden iş biter
                self.finished_job.emit({"cancelled": False, "ok": 0, "skip": 0, "fail": 0})

        with mock.patch.object(job_manager, "JobWorker", Silent):
            code, lines = run_cli("compress", str(self.image), "--out", str(self.tmp / "o"))
        self.assertEqual((code, final(lines)["error"]["code"]), (1, "files_failed"))
        self.assertEqual(final(lines)["files"][0]["status"], "failed")


class TrackerTests(unittest.TestCase):
    def _tracker(self, files=("C:/v.mp4",)):
        writer = ListWriter()
        ctx = cli_io.Context(None, [], {}, writer)
        tracker = cli._CompressTracker(ctx, list(files), {f: "video" for f in files}, {f: 1000 for f in files})
        return tracker, writer

    def test_video_progress_lines_are_throttled(self):
        tracker, writer = self._tracker()
        tracker.on_started("C:/v.mp4")
        for i in range(50):
            tracker.on_progress("C:/v.mp4", i / 50)
        progress = [line for line in writer.lines if line["stage"] == "file_progress"]
        self.assertEqual(len(progress), 1, "50 updates within 0.5 s -> one line")
        self.assertEqual(progress[0]["percent"], 0.0)
        self.assertEqual(progress[0]["index"], 1)

    def test_handler_errors_never_escape_into_qt(self):
        tracker, writer = self._tracker()
        tracker.on_done("C:/v.mp4", "ok", {"in": "x", "out": 1})
        self.assertTrue(tracker.handler_errors)

    def test_video_record_parses_the_method(self):
        rec = cli._file_record("C:/v.mp4", "video", "ok",
                               {"in": 1000, "out": 1000, "msg": "HEVC (CPU)" + job_manager.KEPT_ORIGINAL_SUFFIX,
                                "path": "C:/o/v.mp4"}, 1.234)
        self.assertEqual((rec["method"], rec["encoder"], rec["kept_original"]), ("HEVC (CPU)", "cpu", True))
        self.assertEqual((rec["ratio"], rec["saved_percent"], rec["seconds"]), (1.0, 0.0, 1.23))
        rec = cli._file_record("C:/v.mp4", "video", "ok", {"in": 1000, "out": 250, "msg": "H264 (NVENC)"}, 2)
        self.assertEqual((rec["encoder"], rec["kept_original"], rec["ratio"]), ("nvenc", False, 0.25))
        rec = cli._file_record("C:/v.mp4", "video", "fail", "boom", 0.5)
        self.assertEqual((rec["status"], rec["error"]), ("failed", "boom"))
        rec = cli._file_record("C:/v.mp4", "video", "cancel", None, 0)
        self.assertEqual(rec["status"], "cancelled")


class JobWorkerExtrasTests(TempDirTestCase):
    """file_done ekleri: gercek cikti yolu ve atlama nedeni (pencere ekleri yok sayar)."""

    def test_ok_and_skip_carry_the_output_path(self):
        from _support import SignalLog

        src = make_image(self.tmp / "in" / "x.png", fmt="PNG")
        settings = {
            "sources": [src], "output_dir": str(self.tmp / "out"), "file_type": "all", "scan_subfolders": False,
            "ffmpeg_path": None, "ffprobe_path": None, "gpu_mode": "cpu", "codec": "h264", "bitrate": "auto",
            "crf": 24, "preset": "slow", "audio_bitrate": "128k", "video_res": None, "image_res": None,
            "image_quality": None, "keep_order": True, "lang": "en",
        }
        for expected in ("ok", "skip"):
            worker = job_manager.JobWorker(dict(settings))
            log = SignalLog(worker)
            worker._run_inner()
            path, status, extra = log.done[0]
            self.assertEqual(status, expected)
            self.assertEqual(extra["path"], str(self.tmp / "out" / "x.jpg"), "opaque PNG -> JPEG path")
            if expected == "skip":
                self.assertEqual(extra["reason"], "exists")


# --------------------------------------------------------------------------------------------- yazici
class _FakeApi:
    """_WinHandleSink icin sahte kernel32."""

    STD_OUTPUT_HANDLE = 0xFFFFFFF5
    FILE_TYPE_DISK, FILE_TYPE_CHAR, FILE_TYPE_PIPE = 1, 2, 3

    def __init__(self, handle=None, kind=0, console=False, write_ok=True, attach_ok=True, own_console=True):
        self.handle, self.kind, self.console, self.write_ok, self.attach_ok = handle, kind, console, write_ok, attach_ok
        self.own_console = own_console  # süreç zaten bir konsola bağlı mı (konsol programı)
        self.bytes_written: list[bytes] = []
        self.console_text: list[str] = []
        self.attached = 0
        self.k32 = self
        import ctypes
        from ctypes import wintypes

        self.ctypes, self.wintypes = ctypes, wintypes

    # kernel32 yüzü
    def GetStdHandle(self, which):
        return self.handle

    def GetFileType(self, handle):
        return self.kind

    def WriteFile(self, handle, data, size, written, _):
        if not self.write_ok:
            return False
        self.bytes_written.append(bytes(data[:size]))
        written._obj.value = size
        return True

    def WriteConsoleW(self, handle, text, units, written, _):
        self.console_text.append(text)
        return True

    # _Win32 yüzü
    def valid(self, handle):
        return bool(handle)

    def is_console(self, handle):
        return self.console

    def has_console(self):
        return self.own_console

    def attach_console(self):
        self.attached += 1
        return self.attach_ok

    def handle_ctrl_c(self):
        self.ctrl_c_hooked = True

    def open_console_output(self):
        return 99


class WriterTests(unittest.TestCase):
    def test_pipe_gets_utf8_bytes_with_lf(self):
        api = _FakeApi(handle=5, kind=3)
        sink = cli_io._WinHandleSink(api)
        sink.write('{"a":"ş"}\n')
        self.assertEqual(api.bytes_written, ['{"a":"ş"}\n'.encode("utf-8")])
        self.assertEqual(api.attached, 0)

    def test_redirected_output_from_a_terminal_still_hears_ctrl_c(self):
        # terminalde "> sonuc.jsonl": cikti dosyaya gider, Ctrl+C icin konsola yalnizca olaylar icin baglanilir
        for kind in (1, 3):
            with self.subTest(kind=kind):
                api = _FakeApi(handle=5, kind=kind, own_console=False)
                sink = cli_io._WinHandleSink(api)
                sink.write("a\n")
                self.assertEqual((api.attached, getattr(api, "ctrl_c_hooked", False)), (1, True))
                self.assertEqual((api.bytes_written, api.console_text), ([b"a\n"], []), "output stays redirected")
        api = _FakeApi(handle=5, kind=3, own_console=False, attach_ok=False)  # ajan: konsol yok
        cli_io._WinHandleSink(api).write("a\n")
        self.assertEqual((api.bytes_written, getattr(api, "ctrl_c_hooked", False)), ([b"a\n"], False))

    def test_own_console_gets_unicode(self):
        api = _FakeApi(handle=5, kind=2, console=True)
        cli_io._WinHandleSink(api).write("x\n")
        self.assertEqual(api.console_text, ["x\n"])

    def test_no_handle_attaches_to_the_parent_console_on_a_fresh_line(self):
        api = _FakeApi(handle=None)
        sink = cli_io._WinHandleSink(api)
        sink.write("a\n")
        sink.write("b\n")
        self.assertEqual(api.attached, 1)
        self.assertEqual(api.console_text, ["\r\na\n", "b\n"])
        self.assertTrue(getattr(api, "ctrl_c_hooked", False), "Ctrl+C is hooked after attaching")

    def test_foreign_console_handle_falls_back_to_attaching(self):
        api = _FakeApi(handle=5, kind=2, console=False, write_ok=False)
        cli_io._WinHandleSink(api).write("a\n")
        self.assertEqual(api.attached, 1)
        self.assertEqual(api.console_text, ["\r\na\n"])

    @unittest.skipUnless(sys.platform == "win32", "Windows only")
    def test_real_ctrl_c_hook_registers(self):
        code = ("import sys; sys.path.insert(0, sys.argv[1]); from src.utils import cli_io; "
                "api = cli_io._Win32(); api.handle_ctrl_c(); api.handle_ctrl_c(); print(len(cli_io._CTRL_ROUTINES))")
        proc = subprocess.run([sys.executable, "-B", "-c", code, str(ROOT)], capture_output=True, text=True,
                              timeout=60, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        self.assertEqual((proc.returncode, proc.stdout.strip()), (0, "1"), proc.stderr)

    def test_closed_pipe_is_silently_dropped(self):
        api = _FakeApi(handle=5, kind=3, write_ok=False)
        sink = cli_io._WinHandleSink(api)
        sink.write("a\n")
        sink.write("b\n")
        self.assertEqual(sink.mode, "none")
        self.assertEqual(api.attached, 0)

    def test_nothing_to_write_to(self):
        api = _FakeApi(handle=None, attach_ok=False)
        sink = cli_io._WinHandleSink(api)
        sink.write("a\n")
        self.assertEqual((sink.mode, api.console_text), ("none", []))

    def test_writer_lines_stay_whole_across_threads(self):
        chunks: list[str] = []

        class Sink:
            def write(self, text):
                for part in (text[: len(text) // 2], text[len(text) // 2:]):
                    chunks.append(part)
                    time.sleep(0)

        writer = cli_io.JsonLinesWriter(Sink())
        threads = [threading.Thread(target=lambda n=n: [writer.emit({"n": n, "i": i}) for i in range(50)])
                   for n in range(4)]
        for th in threads:
            th.start()
        for th in threads:
            th.join()
        lines = "".join(chunks).splitlines()
        self.assertEqual(len(lines), 200)
        self.assertTrue(all(json.loads(line) for line in lines))


# --------------------------------------------------------------------------------------------- cikti adlari
class OutputNameTests(unittest.TestCase):
    """JobWorker._claim_output: bu iste iki kaynak ayni cikti adina dusmez (pencere de ayni is kuyrugunu kullanir)."""

    def _worker(self, owners: dict) -> job_manager.JobWorker:
        w = job_manager.JobWorker({})
        w._output_owner = {os.path.normcase(k): v for k, v in owners.items()}
        w._reserved_outputs = set()
        w._claimed_outputs = {}
        return w

    def test_conversion_collision_gets_the_source_extension_tag(self):
        w = self._worker({r"o\a.jpg": r"i\a.jpg", r"o\a.png": r"i\a.png"})
        self.assertEqual(w._claim_output(r"i\a.png", r"o\a.png", ".png"), r"o\a (png).png")
        self.assertEqual(w._claim_output(r"i\a.jpg", r"o\a.jpg", ".jpg"), r"o\a.jpg", "the owner keeps its name")

    @unittest.skipUnless(sys.platform == "win32", "case-insensitive names")
    def test_heic_next_to_jpg_with_other_case(self):
        w = self._worker({r"o\IMG.HEIC": r"i\IMG.HEIC", r"o\IMG.JPG": r"i\IMG.JPG"})
        self.assertEqual(w._claim_output(r"i\IMG.HEIC", r"o\IMG.HEIC", ".heic"), r"o\IMG (heic).HEIC")
        self.assertEqual(w._claim_output(r"i\IMG.JPG", r"o\IMG.JPG", ".jpg"), r"o\IMG.JPG")

    def test_same_name_from_two_folders_gets_a_number(self):
        w = self._worker({r"o\x.jpg": r"C:\a\x.jpg"})
        self.assertEqual(w._claim_output(r"C:\a\x.jpg", r"o\x.jpg", ".jpg"), r"o\x.jpg")
        self.assertEqual(w._claim_output(r"D:\b\x.jpg", r"o\x.jpg", ".jpg"), r"o\x (2).jpg")
        self.assertEqual(w._claim_output(r"E:\c\x.jpg", r"o\x.jpg", ".jpg"), r"o\x (3).jpg")
        self.assertEqual(w._claim_output(r"F:\v.mp4", r"o\v.mp4", ".mp4"), r"o\v.mp4")
        self.assertEqual(w._claim_output(r"G:\v.mp4", r"o\v.mp4", ".mp4"), r"o\v (2).mp4", "videos too")

    def test_a_numbered_name_never_takes_a_real_sources_name(self):
        w = self._worker({r"o\x.jpg": r"C:\x.jpg", r"o\x (2).jpg": r"C:\x (2).jpg"})
        w._claim_output(r"C:\x.jpg", r"o\x.jpg", ".jpg")
        self.assertEqual(w._claim_output(r"D:\x.jpg", r"o\x.jpg", ".jpg"), r"o\x (3).jpg")

    def test_asking_again_returns_the_same_name(self):
        w = self._worker({r"o\x.jpg": r"C:\x.jpg"})
        first = w._claim_output(r"D:\x.jpg", r"o\x.jpg", ".jpg")
        self.assertEqual(w._claim_output(r"D:\x.jpg", r"o\x.jpg", ".jpg"), first, "memory-budget retry")

    def test_without_a_plan_nothing_changes(self):
        self.assertEqual(job_manager.JobWorker({})._claim_output(r"i\a.png", r"o\a.png", ".png"), r"o\a.png")


class OutputNameJobTests(TempDirTestCase):
    """Gercek JobWorker (pencerenin kullandigi): paralel gorsellerde ad cakismasi yok, gunluk satiri var."""

    def _settings(self, sources) -> dict:
        return {
            "sources": [str(p) for p in sources], "output_dir": str(self.tmp / "out"), "file_type": "all",
            "scan_subfolders": False, "ffmpeg_path": None, "ffprobe_path": None, "gpu_mode": "cpu", "codec": "h264",
            "bitrate": "auto", "crf": 24, "preset": "slow", "audio_bitrate": "128k", "video_res": None,
            "image_res": None, "image_quality": None, "keep_order": True, "lang": "en",
        }

    def test_two_sources_with_one_output_name_both_survive(self):
        from _support import SignalLog

        a = make_image(self.tmp / "c" / "x.jpg", size=(300, 200))
        b = make_image(self.tmp / "d" / "x.jpg", size=(150, 100))
        real = job_manager.relative_output
        # Ayni ada dusme (farkli suruculer) benzetimi: iki kaynak da cikti klasorunde x.jpg'ye esler
        with mock.patch.object(job_manager, "relative_output",
                               side_effect=lambda src, common, out: real(os.path.basename(src), ".", out)):
            worker = job_manager.JobWorker(self._settings([a, b]))
            log = SignalLog(worker)
            worker._run_inner()
        self.assertEqual(log.statuses(), ["ok", "ok"])
        paths = {Path(p).parent.name: Path(extra["path"]).name for p, _s, extra in log.done}
        self.assertEqual(paths, {"c": "x.jpg", "d": "x (2).jpg"})
        from PIL import Image

        with Image.open(self.tmp / "out" / "x.jpg") as first, Image.open(self.tmp / "out" / "x (2).jpg") as second:
            self.assertEqual((first.size, second.size), ((300, 200), (150, 100)))
        self.assertTrue(any("x (2).jpg" in line for line in log.logs), log.logs)


# --------------------------------------------------------------------------------------------- kesmeler
class _FakeWorker:
    def __init__(self, interrupts: int, runs_after_stop: int = 3):
        self.interrupts_left = interrupts
        self.after_stop = runs_after_stop
        self.stopped = 0
        self.waits = 0

    def stop(self):
        self.stopped += 1

    def isRunning(self):
        if self.stopped:
            self.after_stop -= 1
            return self.after_stop >= 0
        return True

    def wait(self, ms):
        self.waits += 1
        if self.interrupts_left:
            self.interrupts_left -= 1
            raise KeyboardInterrupt


class InterruptTests(TempDirTestCase):
    def test_second_ctrl_c_keeps_waiting_until_the_worker_has_ended(self):
        worker = _FakeWorker(interrupts=3)
        finishing = mock.Mock()
        ctx = cli_io.Context(None, [], {}, ListWriter(), on_finishing=finishing)
        self.assertTrue(cli._wait_for_worker(worker, ctx))
        self.assertEqual(worker.stopped, 1, "stop is sent once")
        self.assertFalse(worker.isRunning())
        finishing.assert_called_once_with()

    def test_uninterrupted_wait(self):
        class Done(_FakeWorker):
            def isRunning(self):
                return self.waits < 2

        worker = Done(interrupts=0)
        self.assertFalse(cli._wait_for_worker(worker, cli_io.Context(None, [], {}, ListWriter())))
        self.assertEqual(worker.stopped, 0)

    @unittest.skipUnless(sys.platform == "win32", "Windows only")
    def test_double_interrupt_during_compress_keeps_the_file_list_and_leaves_no_partial(self):
        import _thread

        image = make_image(self.tmp / "p.jpg")
        partial = self.tmp / "o" / "p.mcpart.jpg"
        seen: list = []

        class Slow(job_manager.JobWorker):
            def run(self):
                seen.append(self)
                src = self.settings["sources"][0]
                self.file_started.emit(src)
                partial.parent.mkdir(parents=True, exist_ok=True)
                partial.write_bytes(b"half")
                _thread.interrupt_main()  # ilk Ctrl+C
                while not self.cancel_event.is_set():
                    time.sleep(0.02)
                time.sleep(0.2)
                _thread.interrupt_main()  # ikinci Ctrl+C: yarim cikti henuz silinmedi
                time.sleep(0.4)
                partial.unlink()
                self.file_done.emit(src, "cancel", None)
                self.finished_job.emit({"cancelled": True})

        with mock.patch.object(job_manager, "JobWorker", Slow):
            code, lines = run_cli("compress", image, "--out", str(self.tmp / "o"))
        result = final(lines)
        self.assertEqual((code, result["error"]["code"]), (1, "cancelled"))
        self.assertEqual([f["status"] for f in result["files"]], ["cancelled"], "the file list is kept")
        self.assertFalse(partial.exists(), "the worker finished its cleanup")
        self.assertFalse(seen[0].isRunning())

    def test_interrupt_while_the_result_is_written_still_gives_the_result(self):
        import _thread
        import signal

        real_write = cli_io.write_result_file

        def slow_write(path, obj):
            _thread.interrupt_main()  # gec gelen Ctrl+C / baslaticinin kapanmasi
            time.sleep(0.2)
            real_write(path, obj)

        class LateWriter(ListWriter):
            def emit(self, obj):
                if "ok" in obj and hasattr(signal, "SIGINT"):
                    signal.raise_signal(signal.SIGINT)
                    time.sleep(0.1)
                super().emit(obj)

        writer = LateWriter()
        target = self.tmp / "r.json"
        with mock.patch.object(cli_io, "write_result_file", side_effect=slow_write):
            code = cli.main(["profiles", "--result", str(target)], writer=writer)
        self.assertEqual((code, writer.lines[-1]["ok"]), (0, True))
        self.assertEqual(json.loads(target.read_text(encoding="utf-8")), writer.lines[-1])
        self.assertFalse(cli_io._Interrupts.accepting, "the console handler is disarmed after the command")
        self.assertIs(signal.getsignal(signal.SIGINT), signal.default_int_handler, "SIGINT is restored")

    def test_console_events_are_only_accepted_while_a_command_runs(self):
        seen = []

        def probe(ctx):
            seen.append(cli_io._Interrupts.accepting)
            ctx.finishing()
            seen.append(cli_io._Interrupts.accepting)
            return {}

        with mock.patch.object(cli, "_profiles", side_effect=probe):
            code, _lines = run_cli("profiles")
        self.assertEqual((code, seen, cli_io._Interrupts.accepting), (0, [True, False], False))


# --------------------------------------------------------------------------------------------- JSON kodlama
class EncodingTests(TempDirTestCase):
    def test_stdout_lines_are_ascii_and_decode_to_the_same_text(self):
        raw = cli_io._encode_line({"ok": True, "file": "D:\\Fotoğraflar\\ışık.jpg"})
        self.assertTrue(raw.isascii(), raw)
        self.assertIn("\\u011f", raw)
        self.assertEqual(json.loads(raw)["file"], "D:\\Fotoğraflar\\ışık.jpg")
        chunks: list[str] = []

        class Sink:
            def write(self, text):
                chunks.append(text)

        cli_io.JsonLinesWriter(Sink()).emit({"event": "progress", "file": "ş"})
        self.assertEqual(chunks, ['{"event":"progress","file":"\\u015f"}\n'])

    def test_surrogate_file_names_keep_the_result_line_and_file(self):
        name = "bad\udc80name.jpg"  # Windows'ta eslenmemis vekil karakterli dosya adi
        raw = cli_io._encode_line({"ok": True, "file": name})
        self.assertTrue(raw.isascii())
        self.assertEqual(json.loads(raw)["file"], name)
        target = self.tmp / "r.json"
        with mock.patch.object(cli, "_profiles", return_value={"file": name}):
            writer = ListWriter()
            code = cli.main(["profiles", "--result", str(target)], writer=writer)
        self.assertEqual((code, writer.lines[-1]["file"]), (0, name))
        text = target.read_bytes().decode("utf-8")  # gecerli UTF-8
        self.assertEqual(json.loads(text)["file"], name)

    def test_utf8_result_file_keeps_readable_text(self):
        target = self.tmp / "r.json"
        cli_io.write_result_file(str(target), {"file": "ışık"})
        self.assertIn("ışık", target.read_text(encoding="utf-8"))

    def test_nan_and_infinity_become_null(self):
        line = cli_io._encode_line({"ok": True, "ratio": float("nan"), "list": [float("inf"), 1.5]})
        self.assertEqual(json.loads(line), {"ok": True, "ratio": None, "list": [None, 1.5]})

    def test_unencodable_result_still_gives_one_result_line(self):
        loop: dict = {"ok": True}
        loop["self"] = loop
        self.assertEqual(json.loads(cli_io._encode_line(loop))["error"]["code"], "internal_error")
        self.assertIsNone(cli_io._encode_line({"event": "progress", "x": [loop]}), "progress lines are dropped")


# --------------------------------------------------------------------------------------------- konsol baglanma
@unittest.skipUnless(sys.platform == "win32", "Windows only")
class AttachConsoleTests(unittest.TestCase):
    def _api(self, *, parents, own_launcher=True, times_ok=True):
        api = cli_io._Win32()
        calls: list = []

        class K32:
            def AttachConsole(self, pid):
                calls.append(pid)
                return pid != api.ATTACH_PARENT_PROCESS

        class Ctypes:
            @staticmethod
            def get_last_error():
                return 6  # ERROR_INVALID_HANDLE: ust sureçte konsol yok

        api.k32, api.ctypes = K32(), Ctypes()
        api.parent_map = lambda: parents
        api.is_own_launcher = lambda pid: own_launcher
        api.started_before = lambda older, newer: times_ok
        return api, calls

    def test_goes_up_only_from_the_launcher_to_its_parent(self):
        me = os.getpid()
        api, calls = self._api(parents={me: 100, 100: 200, 200: 300})
        self.assertTrue(api.attach_console())
        self.assertEqual(calls, [api.ATTACH_PARENT_PROCESS, 200])

    def test_a_parent_that_is_not_our_launcher_is_not_walked(self):
        me = os.getpid()
        api, calls = self._api(parents={me: 100, 100: 200}, own_launcher=False)
        self.assertFalse(api.attach_console())
        self.assertEqual(calls, [api.ATTACH_PARENT_PROCESS])

    def test_a_reused_parent_id_is_not_trusted(self):
        me = os.getpid()
        api, calls = self._api(parents={me: 100, 100: 200}, times_ok=False)
        self.assertFalse(api.attach_console())
        self.assertEqual(calls, [api.ATTACH_PARENT_PROCESS])

    def test_real_process_start_times(self):
        api = cli_io._Win32()
        self.assertTrue(api.started_before(os.getppid(), os.getpid()))
        self.assertFalse(api.started_before(os.getpid(), os.getppid()))
        self.assertIsNone(api.creation_time(0x7FFFFFF0))
        self.assertFalse(api.is_own_launcher(os.getppid()), "not frozen")


# --------------------------------------------------------------------------------------------- alt surec: main.py --cli
_PROBE_SCRIPT = r"""
import json, os, sys
root = os.environ["MC_CLI_ROOT"]
sys.path.insert(0, root)
os.chdir(os.environ.get("MC_CLI_CWD", root))
sys.argv = ["main.py", "--cli"] + json.loads(os.environ["MC_CLI_ARGS"])
import main
code = main.main()
mods = sys.modules
report = {
    "code": code,
    "widgets": "PyQt6.QtWidgets" in mods, "gui": "PyQt6.QtGui" in mods, "core": "PyQt6.QtCore" in mods,
    "app": None,
    "forbidden": sorted(m for m in ("src.utils.tektik", "src.utils.self_update", "src.utils.updater",
                                    "src.utils.update_installer", "src.utils.startup", "src.utils.notify",
                                    "src.utils.crashlog", "src.utils.theme_manager", "src.utils.taskbar",
                                    "src.utils.window_geometry", "src.gui") if m in mods),
}
if report["core"]:
    from PyQt6.QtCore import QCoreApplication
    report["app"] = QCoreApplication.instance() is not None
with open(os.environ["MC_CLI_REPORT"], "w", encoding="utf-8") as fh:
    json.dump(report, fh)
sys.exit(code)
"""


class MainEntryTests(TempDirTestCase):
    """Gercek giris noktasi alt surecte, borulu stdout ile (bir ajanin cagirdigi gibi)."""

    def _run(self, *argv: str, cwd=None) -> tuple[int, list[dict], dict, bytes]:
        stamp = time.monotonic_ns()
        report = self.tmp / f"report_{stamp}.json"
        self.roaming, self.local = self.tmp / f"roaming_{stamp}", self.tmp / f"local_{stamp}"
        self.roaming.mkdir()
        self.local.mkdir()
        env = dict(os.environ, MC_CLI_ROOT=str(ROOT), MC_CLI_ARGS=json.dumps(list(argv)), MC_CLI_REPORT=str(report),
                   APPDATA=str(self.roaming), LOCALAPPDATA=str(self.local))
        if cwd:
            env["MC_CLI_CWD"] = str(cwd)
        proc = subprocess.run([sys.executable, "-B", "-c", _PROBE_SCRIPT], capture_output=True, env=env, timeout=180,
                              stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        lines = [json.loads(line) for line in proc.stdout.decode("utf-8").splitlines()]
        return proc.returncode, lines, json.loads(report.read_text(encoding="utf-8")), proc.stdout

    def app_files_written(self) -> list[str]:
        """Uygulamanin ayar/veri klasorlerine yazilanlar (surucu onbellekleri haric); yalnizca gunluk beklenir."""
        written = self.listing(self.roaming / "MediaCompressor") if (self.roaming / "MediaCompressor").exists() else []
        if (self.local / "MediaCompressor").exists():
            written += self.listing(self.local / "MediaCompressor")
        return [w for w in written if not w.startswith("logs/")]

    def assertNoWindowStack(self, report: dict, core_expected: bool) -> None:
        self.assertFalse(report["widgets"], "PyQt6.QtWidgets must not be imported in the CLI branch")
        self.assertFalse(report["gui"], "PyQt6.QtGui must not be imported in the CLI branch")
        self.assertEqual(report["core"], core_expected)
        self.assertIn(report["app"], (None, False), "no Q(Core)Application is created")
        self.assertEqual(report["forbidden"], [], "no Katılımsız/update/autostart/notification/GUI module")

    def test_version_and_profiles_load_no_qt_at_all(self):
        for argv in (("version",), ("profiles",), ("help",)):
            with self.subTest(argv=argv):
                code, lines, report, raw = self._run(*argv)
                self.assertEqual(code, 0)
                self.assertEqual(len(lines), 1)
                self.assertTrue(lines[0]["ok"])
                self.assertNotIn(b"\r\n", raw, "JSON Lines end with LF")
                self.assertNoWindowStack(report, core_expected=False)
                self.assertEqual(self.app_files_written(), [])

    def test_compress_runs_the_worker_without_qt_widgets_or_an_application(self):
        src = make_image(self.tmp / "in" / "foto şğ.jpg", size=(500, 400), quality=98)
        code, lines, report, raw = self._run("compress", src, "--out", str(self.tmp / "out çı"))
        self.assertEqual(code, 0, lines[-1] if lines else raw)
        self.assertEqual(lines[-1]["files"][0]["output"], str(self.tmp / "out çı" / "foto şğ.jpg"))
        self.assertTrue(os.path.isfile(lines[-1]["files"][0]["output"]))
        self.assertNoWindowStack(report, core_expected=True)
        self.assertEqual(self.app_files_written(), [], "no settings or counters are saved")

    def test_probe_image_and_exit_codes(self):
        src = make_image(self.tmp / "p.jpg", size=(64, 48))
        code, lines, report, _ = self._run("probe", src)
        self.assertEqual((code, lines[-1]["kind"], lines[-1]["width"]), (0, "image", 64))
        self.assertNoWindowStack(report, core_expected=False)
        code, lines, _, _ = self._run("probe", str(self.tmp / "nope.mp4"))
        self.assertEqual((code, lines[-1]["error"]["code"]), (2, "path_not_found"))
        empty = self.tmp / "empty"
        empty.mkdir()
        code, lines, _, _ = self._run("compress", str(empty), "--out", str(self.tmp / "o"))
        self.assertEqual((code, lines[-1]["error"]["code"]), (1, "no_files"))

    def test_relative_paths_are_resolved_against_the_callers_folder(self):
        make_image(self.tmp / "rel.jpg")
        code, lines, _, _ = self._run("compress", "rel.jpg", "--out", "o", cwd=self.tmp)
        self.assertEqual(code, 0, lines[-1])
        self.assertTrue((self.tmp / "o" / "rel.jpg").is_file())

    def test_main_script_passes_the_exit_code(self):
        proc = subprocess.run([sys.executable, "-B", str(ROOT / "main.py"), "--cli", "bogus"], capture_output=True,
                              timeout=120, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        self.assertEqual(proc.returncode, 2)
        self.assertEqual(json.loads(proc.stdout.decode("utf-8"))["error"]["code"], "unknown_command")


# --------------------------------------------------------------------------------------------- gercek ffmpeg
@unittest.skipUnless(FFMPEG and FFPROBE, "ffmpeg/ffprobe not on PATH")
class RealFfmpegTests(TempDirTestCase):
    def setUp(self):
        super().setUp()
        self.clip = self.tmp / "klip.mp4"
        subprocess.run(
            [FFMPEG, "-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
             "testsrc2=size=640x360:rate=25:duration=2", "-f", "lavfi", "-i", "sine=frequency=440:duration=2",
             "-c:v", "libx264", "-preset", "ultrafast", "-crf", "8", "-pix_fmt", "yuv420p", "-c:a", "aac",
             "-shortest", str(self.clip)],
            check=True, timeout=120, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW,
        )

    def test_probe_video(self):
        code, lines = run_cli("probe", str(self.clip))
        self.assertEqual(code, 0, lines[-1])
        info = final(lines)
        self.assertEqual(info["kind"], "video")
        self.assertTrue(info["supported"])
        self.assertAlmostEqual(info["duration_seconds"], 2.0, delta=0.2)
        self.assertEqual((info["video"]["codec"], info["video"]["width"], info["video"]["height"]), ("h264", 640, 360))
        self.assertAlmostEqual(info["video"]["fps"], 25.0, places=1)
        self.assertEqual(info["audio"], [{"codec": "aac"}])
        self.assertEqual(info["bit_rate"], int(info["size_bytes"] * 8 / info["duration_seconds"]))

    def test_compress_video_on_the_cpu(self):
        out = self.tmp / "out"
        code, lines = run_cli("compress", str(self.clip), "--gpu", "cpu", "--res", "720p", "--remove-audio",
                              "--out", str(out))
        self.assertEqual(code, 0, lines[-1])
        rec = final(lines)["files"][0]
        self.assertEqual((rec["status"], rec["encoder"], rec["kind"]), ("ok", "cpu", "video"))
        self.assertTrue(os.path.isfile(rec["output"]))
        self.assertLess(rec["output_bytes"], rec["input_bytes"])
        stages = [line.get("stage") for line in lines[:-1]]
        self.assertNotIn("prepare", stages, "--gpu cpu skips GPU detection")
        self.assertIn("file_progress", stages)
        code, lines = run_cli("probe", rec["output"])
        self.assertEqual(final(lines)["audio"], [], "--remove-audio drops the audio track")


if __name__ == "__main__":
    unittest.main()
