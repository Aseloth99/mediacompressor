"""crash.log boyut siniri: acilista 1 MB'tan buyukse `crash.log.1` olur, yenisi baslar; acilis asla bu yuzden durmaz."""

from __future__ import annotations

import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, os.path.dirname(__file__))
from _support import TempDirTestCase  # noqa: E402

from src.utils import crashlog  # noqa: E402


class CrashLogCapTests(TempDirTestCase):
    def setUp(self) -> None:
        super().setUp()
        self.log = Path(self.tmp) / "crash.log"

    def test_the_limit_is_one_megabyte(self) -> None:
        self.assertEqual(crashlog.MAX_CRASH_LOG_BYTES, 1024 * 1024)

    def test_small_or_missing_file_is_left_alone(self) -> None:
        self.assertFalse(crashlog.rotate_crash_log(self.log))
        self.log.write_bytes(b"x" * crashlog.MAX_CRASH_LOG_BYTES)  # tam sinir: buyuk degil
        self.assertFalse(crashlog.rotate_crash_log(self.log))
        self.assertEqual(self.listing(self.tmp), ["crash.log"])

    def test_big_file_becomes_dot_one_and_replaces_the_old_one(self) -> None:
        (Path(self.tmp) / "crash.log.1").write_bytes(b"cok eski")
        self.log.write_bytes(b"y" * (crashlog.MAX_CRASH_LOG_BYTES + 1))
        self.assertTrue(crashlog.rotate_crash_log(self.log))
        self.assertEqual(self.listing(self.tmp), ["crash.log.1"])
        self.assertEqual((Path(self.tmp) / "crash.log.1").stat().st_size, crashlog.MAX_CRASH_LOG_BYTES + 1)

    def test_a_locked_file_never_fails_startup(self) -> None:
        self.log.write_bytes(b"z" * 64)
        with mock.patch.object(crashlog.os, "replace", side_effect=PermissionError("kilitli")):
            self.assertFalse(crashlog.rotate_crash_log(self.log, limit=10))
        self.assertTrue(self.log.is_file())

    def test_install_rotates_before_opening_the_log(self) -> None:
        self.log.write_bytes(b"w" * (crashlog.MAX_CRASH_LOG_BYTES + 64))
        with mock.patch.object(crashlog, "crash_log_path", return_value=self.log), \
                mock.patch.object(crashlog, "_log_handle", None), \
                mock.patch.object(crashlog.faulthandler, "enable") as enable, \
                mock.patch.object(sys, "excepthook", sys.excepthook):
            self.assertEqual(crashlog.install_crash_log(), self.log)
            handle = crashlog._log_handle
            self.assertIsNotNone(handle)
            handle.close()
        enable.assert_called_once()
        self.assertEqual(self.listing(self.tmp), ["crash.log", "crash.log.1"])
        self.assertEqual(self.log.stat().st_size, 0, "yeni, bos dosya basladi")
        self.assertEqual((Path(self.tmp) / "crash.log.1").stat().st_size, crashlog.MAX_CRASH_LOG_BYTES + 64)

    def test_install_survives_a_rotation_that_blows_up(self) -> None:
        self.log.write_bytes(b"w" * 64)
        with mock.patch.object(crashlog, "crash_log_path", return_value=self.log), \
                mock.patch.object(crashlog, "_log_handle", None), \
                mock.patch.object(crashlog.faulthandler, "enable"), \
                mock.patch.object(Path, "stat", side_effect=OSError("erisim yok")), \
                mock.patch.object(sys, "excepthook", sys.excepthook):
            self.assertEqual(crashlog.install_crash_log(), self.log)
            handle = crashlog._log_handle
            if handle is not None:
                handle.close()


if __name__ == "__main__":
    unittest.main()
