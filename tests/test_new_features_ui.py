"""Arayuz: Boyut Siniri (profil satirinda), Resim Bicimi, Ust Veri (Gelismis Ayarlar), Gonder menusu (Ayarlar) ve
ikinci baslatmanin dosya iletmesi. Gercek pencereler (offscreen); Gonder klasoru test kumunda (MC_SENDTO_DIR)."""

from __future__ import annotations

import os
import sys
import unittest
from copy import deepcopy
from pathlib import Path
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
if os.name == "nt":
    os.environ.setdefault("QT_QPA_FONTDIR", os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts"))
sys.path.insert(0, os.path.dirname(__file__))
from _support import TempDirTestCase, make_image  # noqa: E402

from PyQt6.QtCore import QEventLoop, QTimer  # noqa: E402
from PyQt6.QtWidgets import QApplication  # noqa: E402

from src.core import target_size  # noqa: E402
from src.gui import main_window as mw  # noqa: E402
from src.gui import message_box  # noqa: E402
from src.gui.main_window import MainWindow  # noqa: E402
from src.gui.settings_dialog import SettingsDialog  # noqa: E402
from src.utils import instance_link, instance_message, locales, send_to  # noqa: E402
from src.utils.config import DEFAULTS, Config  # noqa: E402
from src.utils.locales import LOCALES, t  # noqa: E402
from src.utils.theme_manager import ThemeManager  # noqa: E402


def _config(**overrides) -> Config:
    cfg = object.__new__(Config)
    cfg.path, cfg._seed_path, cfg.data = "", None, deepcopy(DEFAULTS)
    cfg.save = lambda *a, **k: None
    cfg.data["show_notifications"] = False
    cfg.data.update(overrides)
    return cfg


def _settle(ms: int = 30) -> None:
    loop = QEventLoop()
    QTimer.singleShot(ms, loop.quit)
    loop.exec()


class _Base(TempDirTestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.app = QApplication.instance() or QApplication([])

    def tearDown(self) -> None:
        message_box.reset_configuration()
        locales.set_ui_language(None)
        super().tearDown()

    def make_window(self, **cfg) -> MainWindow:
        theme = ThemeManager(self.app)
        theme.apply_from_setting("dark")
        with mock.patch.object(MainWindow, "_prepare_ffmpeg", lambda *a, **k: None):
            win = MainWindow(_config(**cfg), theme, mock.MagicMock(), mock.MagicMock())
        win._quitting = True
        self.addCleanup(win.close)
        return win

    def job_settings(self, win) -> dict:
        """İşe giden ayarlar (kuyrukta bir dosya olmalı)."""
        if not win.sources:
            win._add_sources([make_image(self.tmp / "kuyruk.jpg")])
        settings = win._collect_settings()
        self.assertIsNotNone(settings)
        return settings


class TargetComboTests(_Base):
    def test_items_and_default(self) -> None:
        win = self.make_window()
        combo = win.target_combo
        self.assertEqual([combo.itemData(i) for i in range(combo.count())],
                         ["off", "discord", "email", "whatsapp", mw.CUSTOM_RES])
        self.assertEqual([combo.itemText(i) for i in range(combo.count())],
                         [t("target_off", "tr"), "Discord · 10 MB", "E-posta · 20 MB", "WhatsApp · 64 MB", t("custom_option", "tr")])
        self.assertEqual(win._target_choice(), "off")
        self.assertIsNone(self.job_settings(win)["target_bytes"])

    def test_preset_goes_into_the_job_and_is_remembered(self) -> None:
        win = self.make_window()
        win.target_combo.setCurrentIndex(win.target_combo.findData("whatsapp"))
        self.assertEqual(self.job_settings(win)["target_bytes"], 64_000_000)
        win._save_choices()
        self.assertEqual(win.config.data["target_size"], "whatsapp")
        again = self.make_window(target_size="whatsapp")
        self.assertEqual(again._target_choice(), "whatsapp")
        self.assertTrue(again.target_lab.property("active"), "sınır açıkken etiket vurgulu")
        self.assertIn("64 MB", again.target_combo.toolTip())

    def test_limit_does_not_turn_the_profile_custom(self) -> None:
        win = self.make_window()
        before = win.config.data.get("profile")
        win.target_combo.setCurrentIndex(win.target_combo.findData("discord"))
        win.image_format.setCurrentIndex(win.image_format.findData("webp"))
        win.adv_dialog.set_metadata_choice("strip_all")
        win._save_choices()
        self.assertEqual(win.config.data.get("profile"), before)
        self.assertNotEqual(win.config.data.get("profile"), "custom")

    def test_custom_value_via_dialog(self) -> None:
        win = self.make_window()
        idx = win.target_combo.findData(mw.CUSTOM_RES)
        with mock.patch.object(mw.InputDialog, "getDouble", return_value=(7.5, True)) as ask:
            win.target_combo.setCurrentIndex(idx)
            win._on_target_activated(idx)
        self.assertEqual(ask.call_args.kwargs["min"], target_size.CUSTOM_MIN_MB)
        self.assertEqual(win._target_choice(), "7.5mb")
        self.assertEqual(win.target_combo.currentText(), "Özel · 7.5 MB")
        self.assertEqual(self.job_settings(win)["target_bytes"], 7_500_000)
        win._save_choices()
        again = self.make_window(target_size=win.config.data["target_size"])
        self.assertEqual(again.target_combo.currentText(), "Özel · 7.5 MB", "özel değer listede kalır")

    def test_cancelled_custom_keeps_the_previous_choice(self) -> None:
        win = self.make_window(target_size="email")
        idx = win.target_combo.findData(mw.CUSTOM_RES)
        with mock.patch.object(mw.InputDialog, "getDouble", return_value=(0.0, False)):
            win.target_combo.setCurrentIndex(idx)
            win._on_target_activated(idx)
        self.assertEqual(win._target_choice(), "email")
        self.assertEqual(win.target_combo.currentData(), "email")

    def test_broken_config_value_falls_back_to_off(self) -> None:
        win = self.make_window(target_size="çok büyük", image_format="bmp", metadata="?")
        self.assertEqual(win._target_choice(), "off")
        self.assertEqual(win._format_choice(), "original")
        self.assertEqual(win.adv_dialog.metadata_choice(), "keep")

    def test_english_labels_and_live_language_switch(self) -> None:
        win = self.make_window(target_size="discord")
        win.lang = "en"
        locales.set_ui_language("en")
        win._retranslate_ui()
        self.assertEqual(win.target_lab.text(), "Size Limit")
        self.assertEqual(win.target_combo.currentText(), "Discord · 10 MB")
        self.assertEqual(win.target_combo.itemText(0), LOCALES["en"]["target_off"])
        self.assertEqual(win.format_lab.text(), "Image Format")
        self.assertEqual(win.adv_dialog.metadata_lab.text(), LOCALES["en"]["adv_metadata"])


class FormatAndMetadataTests(_Base):
    def test_format_box_only_with_images(self) -> None:
        win = self.make_window()
        win.show()
        vid = self.tmp / "v.mp4"
        vid.write_bytes(b"\0" * 10)
        win._add_sources([str(vid)])
        _settle()
        self.assertFalse(win.format_box.isVisible())
        win._add_sources([make_image(self.tmp / "p.jpg")])
        _settle()
        self.assertTrue(win.format_box.isVisible())
        self.assertTrue(win.target_combo.isVisible(), "boyut sınırı her zaman görünür")

    def test_format_and_metadata_reach_the_job(self) -> None:
        win = self.make_window(image_format="avif", metadata="strip_gps")
        s = self.job_settings(win)
        self.assertEqual((s["image_format"], s["metadata"]), ("avif", "strip_gps"))
        self.assertEqual(win.format_hint.text(), t("image_format_hint_avif", "tr"))
        self.assertEqual(win.adv_dialog.metadata_hint.text(), t("metadata_hint_strip_gps", "tr"))

    def test_every_format_and_metadata_choice_has_strings(self) -> None:
        for lang in ("tr", "en"):
            for fmt in ("original", "jpeg", "webp", "avif", "jxl"):
                self.assertIn(f"image_format_{fmt}", LOCALES[lang])
                self.assertIn(f"image_format_hint_{fmt}", LOCALES[lang])
            for key in ("keep", "strip_gps", "strip_all"):
                self.assertIn(f"metadata_{key}", LOCALES[lang])
                self.assertIn(f"metadata_hint_{key}", LOCALES[lang])


class ExternalPathsTests(_Base):
    def test_paths_are_added_to_the_queue(self) -> None:
        win = self.make_window()
        a = make_image(self.tmp / "a.jpg")
        win.paths_received.emit([a, str(self.tmp / "yok.jpg")])
        self.assertEqual(win.sources, [os.path.abspath(a)])

    def test_paths_wait_while_a_job_runs(self) -> None:
        win = self.make_window()
        a = make_image(self.tmp / "a.jpg")
        b = make_image(self.tmp / "b.jpg")
        win.toast = mock.MagicMock()
        with mock.patch.object(MainWindow, "_job_running", return_value=True):
            win.add_external_paths([a])
            win.add_external_paths([b, a])
        self.assertEqual(win.sources, [])
        self.assertEqual(win._pending_external, [os.path.abspath(a), os.path.abspath(b)])
        self.assertIn("2", win.toast.show_message.call_args.args[0])
        win._flush_pending_external()
        self.assertEqual(win.sources, [os.path.abspath(a), os.path.abspath(b)])
        self.assertEqual(win._pending_external, [])


class InstanceLinkTests(_Base):
    """İkinci başlatma -> çalışan kopya: gerçek yerel soket, onay, sınırlar."""

    def setUp(self) -> None:
        super().setUp()
        import uuid

        self.name = f"mc-test-{uuid.uuid4().hex[:10]}"
        self.server = instance_link.listen(self.name)
        self.addCleanup(self.server.close)
        self.raised, self.got = [], []
        instance_link.serve(self.server, lambda: self.raised.append(1), self.got.append)

    def send_in_thread(self, func):
        import threading

        result = {}
        worker = threading.Thread(target=lambda: result.setdefault("value", func()), daemon=True)
        worker.start()
        loop_until = __import__("time").monotonic() + 15
        while worker.is_alive() and __import__("time").monotonic() < loop_until:
            _settle(20)
        worker.join(1)
        _settle(50)
        return result.get("value")

    def test_paths_are_delivered_and_acknowledged(self) -> None:
        paths = [r"C:\Fotoğraflar\çiçek.jpg", r"D:\Videolar"]
        ok = self.send_in_thread(lambda: instance_link.send(self.name, paths, connect_wait=3))
        self.assertTrue(ok)
        self.assertEqual(self.got, [paths])
        self.assertEqual(self.raised, [1])

    def test_raise_only(self) -> None:
        self.assertTrue(self.send_in_thread(lambda: instance_link.send(self.name, [], connect_wait=3)))
        self.assertEqual((self.raised, self.got), ([1], []))

    def test_no_server_means_not_delivered(self) -> None:
        self.assertFalse(instance_link.send(self.name + "-yok", ["C:\\a.jpg"], connect_wait=0.3))

    def test_old_clients_raise_without_terminator_still_works(self) -> None:
        from PyQt6.QtNetwork import QLocalSocket

        def old_client():
            sock = QLocalSocket()
            sock.connectToServer(self.name)
            sock.waitForConnected(2000)
            sock.write(instance_message.encode(["C:\\eski.jpg"]))
            sock.waitForBytesWritten(1000)
            sock.disconnectFromServer()
            return True

        self.send_in_thread(old_client)
        self.assertEqual(self.got, [["C:\\eski.jpg"]])

    def test_oversized_message_is_dropped(self) -> None:
        with mock.patch.object(instance_link, "MAX_MESSAGE", 64):
            ok = self.send_in_thread(lambda: instance_link.send(self.name, ["C:\\" + "x" * 200 + ".jpg"],
                                                                connect_wait=3, ack_wait_ms=1500))
        self.assertFalse(ok, "onay yok: ikinci başlatma hata koduyla çıkar")
        self.assertEqual(self.got, [])

    def test_socket_name_is_per_user(self) -> None:
        with mock.patch.dict(os.environ, {"USERDOMAIN": "PC", "USERNAME": "ayse"}):
            a = instance_link.user_socket_name("MC")
        with mock.patch.dict(os.environ, {"USERDOMAIN": "PC", "USERNAME": "mehmet"}):
            b = instance_link.user_socket_name("MC")
        self.assertNotEqual(a, b)
        self.assertTrue(a.startswith("MC-"))

    def test_main_uses_the_link_and_cleans_up_on_uninstall(self) -> None:
        from _support import ROOT

        source = (ROOT / "main.py").read_text(encoding="utf-8")
        self.assertIn("instance_link.user_socket_name(SOCKET_NAME)", source)
        self.assertIn("cleanup=send_to.remove", source)
        self.assertIn("return 1", source, "iletilemeyen Gönder öğeleri sessizce kaybolmaz")


class PendingPersistTests(_Base):
    def test_pending_items_survive_a_restart(self) -> None:
        win = self.make_window()
        a = make_image(self.tmp / "a.jpg")
        win.toast = mock.MagicMock()
        with mock.patch.object(MainWindow, "_job_running", return_value=True):
            win.add_external_paths([a])
        self.assertEqual(win.config.data["pending_paths"], [os.path.abspath(a)])
        again = self.make_window(pending_paths=[os.path.abspath(a), str(self.tmp / "silindi.jpg")])
        again._restore_pending_external()
        self.assertEqual(again.sources, [os.path.abspath(a)])
        self.assertEqual(again.config.data["pending_paths"], [])
        win._flush_pending_external()
        self.assertEqual(win.config.data["pending_paths"], [])


class InstanceMessageTests(TempDirTestCase):
    def test_round_trip_with_turkish_names(self) -> None:
        paths = [r"C:\Fotoğraflar\çiçek şöyle.jpg", r"D:\Videolar"]
        self.assertEqual(instance_message.decode(instance_message.encode(paths)), paths)

    def test_raise_stays_compatible(self) -> None:
        self.assertEqual(instance_message.encode([]), b"raise")
        self.assertEqual(instance_message.decode(b"raise"), [])
        self.assertEqual(instance_message.decode(b"add\n\xff\xfe"), [])
        self.assertEqual(instance_message.decode(b""), [])

    def test_external_paths_from_argv(self) -> None:
        a = make_image(self.tmp / "a.jpg")
        argv = ["main.py", "--minimized", a, "--wait-pid", "123", "rel.jpg", str(self.tmp / "yok.jpg"), a,
                str(self.tmp)]
        self.assertEqual(instance_message.external_paths(argv), [a, str(self.tmp)])


@unittest.skipUnless(send_to.supported(), "yalnızca Windows")
class SendToTests(_Base):
    def setUp(self) -> None:
        super().setUp()
        self.folder = self.tmp / "SendTo"
        patcher = mock.patch.dict(os.environ, {send_to.ENV_OVERRIDE: str(self.folder)})
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_install_points_at_this_copy_and_remove_cleans_up(self) -> None:
        from src.utils import tektik

        lnk = send_to.install("Medya Sıkıştırıcı", "MediaCompressor.App", "d")
        self.assertEqual(lnk.parent, self.folder)
        self.assertEqual(send_to.installed(), lnk)
        target, _args = send_to.launch_command()
        self.assertEqual(os.path.normcase(tektik.shortcut_target(lnk)), os.path.normcase(str(target)))
        self.assertFalse(send_to.refresh("Medya Sıkıştırıcı", "MediaCompressor.App"), "zaten doğru yerde")
        # Dil değişince eski adlı kısayol kalmaz
        send_to.install("Media Compressor", "MediaCompressor.App")
        self.assertEqual(sorted(p.name for p in self.folder.iterdir()), ["Media Compressor.lnk"])
        send_to.remove()
        self.assertEqual(list(self.folder.iterdir()), [])
        send_to.remove()  # yokken de sorun yok

    def test_refresh_moves_a_stale_shortcut(self) -> None:
        from src.utils import tektik

        self.folder.mkdir()
        stale = self.folder / "Medya Sıkıştırıcı.lnk"
        tektik.make_shortcut(stale, Path(os.environ.get("WINDIR", "C:\\Windows")) / "notepad.exe",
                             "MediaCompressor.App", "")
        self.assertTrue(send_to.refresh("Medya Sıkıştırıcı", "MediaCompressor.App"))
        target, _ = send_to.launch_command()
        self.assertEqual(os.path.normcase(tektik.shortcut_target(send_to.installed())), os.path.normcase(str(target)))

    def test_language_change_renames_the_shortcut(self) -> None:
        send_to.install("Medya Sıkıştırıcı", "MediaCompressor.App")
        win = self.make_window(send_to=True)
        win._set_language("en")
        self.assertEqual(sorted(p.name for p in self.folder.iterdir()), ["Media Compressor.lnk"])
        self.assertFalse(send_to.refresh("Media Compressor", "MediaCompressor.App"), "zaten doğru adla")

    def test_default_folder_is_the_real_send_to(self) -> None:
        with mock.patch.dict(os.environ, {send_to.ENV_OVERRIDE: ""}):
            self.assertEqual(send_to.sendto_dir().name, "SendTo")

    def _dialog(self, **cfg):
        theme = ThemeManager(self.app)
        theme.apply_from_setting("dark")
        config = _config(**cfg)
        dlg = SettingsDialog(config, r"C:\ffmpeg\bin\ffmpeg.exe", "NVIDIA GeForce RTX (NVENC)", None, theme=theme)
        self.addCleanup(dlg.deleteLater)
        return dlg, config

    def test_settings_row_creates_and_removes_the_shortcut(self) -> None:
        dlg, config = self._dialog()
        self.assertFalse(dlg.send_to.isChecked(), "varsayılan kapalı")
        self.assertEqual(dlg.send_to.text(), "Gönder Menüsünde Göster")
        dlg.send_to.setChecked(True)
        dlg._apply_send_to()
        self.assertTrue(config.data["send_to"])
        self.assertTrue((self.folder / "Medya Sıkıştırıcı.lnk").is_file())
        dlg2, config2 = self._dialog(send_to=True)
        self.assertTrue(dlg2.send_to.isChecked())
        dlg2.send_to.setChecked(False)
        dlg2._apply_send_to()
        self.assertFalse(config2.data["send_to"])
        self.assertFalse(self.folder.exists() and any(self.folder.iterdir()))

    def test_failure_is_reported_and_setting_stays_off(self) -> None:
        dlg, config = self._dialog()
        dlg.send_to.setChecked(True)
        with mock.patch.object(send_to, "install", side_effect=OSError("kilitli")), \
                mock.patch("src.gui.settings_dialog.MessageBox.warning") as warn:
            dlg._apply_send_to()
        self.assertFalse(config.data["send_to"])
        self.assertIn("kilitli", warn.call_args.args[2])


if __name__ == "__main__":
    unittest.main()
