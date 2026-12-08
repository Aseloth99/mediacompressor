"""Testler GERCEK kayit defterine yazamaz (HKCU Run dahil) ve offscreen Qt gercek yazi tipleriyle calisir.

Koruma `_support.py` icinde kurulur; burada kilidin gercekten kapali oldugu, okumanin calistigi ve uygulamanin
"Acilista Baslat" kodunun kilit altinda hicbir sey yazamadigi dogrulanir. Bu dosyadaki yazma cagrilari gercek
`winreg` islevlerine ULASMAZ: once kilidin kurulu oldugu denetlenir.
"""

from __future__ import annotations

import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(__file__))
import _support  # noqa: E402

from src.utils import startup  # noqa: E402

RUN_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Run"


@unittest.skipUnless(os.name == "nt", "Windows")
class RegistryGuardTests(unittest.TestCase):
    def setUp(self) -> None:
        import winreg

        self.winreg = winreg
        self.assertTrue(getattr(winreg, "_mc_test_guard", False), "kilit kurulu degilse hicbir yazma denenmez")
        # bu dosya kilidi bilerek dener: kendi denemelerini sonunda listeden siler (conftest'in "yazmaya calisan test
        # basarisizdir" denetimi yalnizca istenmeyen denemeleri gorsun)
        self._before = len(_support.REGISTRY_WRITE_ATTEMPTS)
        self.addCleanup(self._forget_attempts)

    def _forget_attempts(self) -> None:
        del _support.REGISTRY_WRITE_ATTEMPTS[self._before:]

    def _attempts(self) -> list:
        return _support.REGISTRY_WRITE_ATTEMPTS[self._before:]

    def test_every_write_function_is_blocked(self) -> None:
        winreg = self.winreg
        for name in ("SetValueEx", "SetValue", "DeleteValue", "DeleteKey", "CreateKey", "CreateKeyEx"):
            with self.assertRaises(AssertionError, msg=name):
                getattr(winreg, name)(winreg.HKEY_CURRENT_USER, "Software\\MediaCompressorTestGuard")
        self.assertEqual(len(self._attempts()), 6)

    def test_opening_a_key_for_writing_is_blocked_but_reading_works(self) -> None:
        winreg = self.winreg
        for access in (winreg.KEY_SET_VALUE, winreg.KEY_ALL_ACCESS, winreg.KEY_WRITE, winreg.KEY_READ | winreg.KEY_SET_VALUE):
            with self.assertRaises(AssertionError):
                winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, access)
            with self.assertRaises(AssertionError):
                winreg.OpenKeyEx(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, access)
        key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, winreg.KEY_READ)
        winreg.CloseKey(key)
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as key:  # varsayilan erisim = okuma
            winreg.QueryInfoKey(key)

    @unittest.skipUnless(sys.platform == "win32", "Windows")
    def test_start_at_login_code_cannot_touch_the_real_run_key(self) -> None:
        with mock.patch.object(startup, "log_error"), mock.patch.object(startup, "log_info"):
            self.assertFalse(startup.add_to_startup(minimized=True), "kilit altinda yazamaz")
            self.assertFalse(startup.remove_from_startup())
        kinds = [name for name, _args in self._attempts()]
        self.assertEqual(kinds, ["OpenKey(write)", "OpenKey(write)"], "ikisi de anahtari yazma erisimiyle acarken durduruldu")
        startup.is_in_startup()  # okuma serbest: istisna yok

    def test_guard_is_installed_once(self) -> None:
        opener = self.winreg.OpenKey
        _support._install_registry_guard()
        self.assertIs(self.winreg.OpenKey, opener)


class TestEnvironmentTests(unittest.TestCase):
    def test_qt_runs_offscreen_with_real_fonts(self) -> None:
        self.assertEqual(os.environ.get("QT_QPA_PLATFORM"), "offscreen")
        if os.name == "nt":
            fontdir = os.environ.get("QT_QPA_FONTDIR", "")
            self.assertTrue(fontdir, "QT_QPA_FONTDIR ayarli olmali")
            self.assertTrue(os.path.isdir(fontdir), fontdir)

    def test_profile_folders_are_sandboxed(self) -> None:
        for name in ("APPDATA", "LOCALAPPDATA"):
            self.assertEqual(os.environ[name], _support._SANDBOX, name)

    def test_every_test_file_that_selects_offscreen_also_sets_the_font_dir(self) -> None:
        shared_copies = {"test_message_box.py", "test_notify.py", "test_autostart_unix.py", "test_update_check_ui.py"}
        tests = os.path.dirname(os.path.abspath(__file__))
        marker = 'os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")'
        for name in sorted(os.listdir(tests)):
            if not name.endswith(".py") or name in shared_copies:
                continue
            with open(os.path.join(tests, name), encoding="utf-8") as handle:
                lines = handle.read().splitlines()
            if marker in lines:  # modul duzeyinde (girintisiz) ayarlayanlar
                self.assertTrue(any("QT_QPA_FONTDIR" in line for line in lines), name)


if __name__ == "__main__":
    unittest.main()
