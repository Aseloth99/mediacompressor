"""Sıkıştırma sürerken güncelleme (Qt offscreen, ağ ve exe yok).

İş sürerken pencerede birincil düğme "İş Bitince Güncelle" (indirir, iş bitince kurar), ikincil "Şimdi Güncelle" (önce
sorar, evetse sıkıştırmayı durdurup kurar); iş yokken pencere eskisi gibidir. İş sürerken HİÇBİR yol kurmaz/yeniden
başlatmaz; iş bitince yalnızca uygulama boştaysa (kuyrukta dosya kalmadı, başka pencere açık değil) yeniden başlar,
değilse tıklanabilir "hazır" bildirimi çıkar. Bekleyen kurulum ilerleme satırında bir baloncukla görünür."""

from __future__ import annotations

import os
import sys
import types
import unittest
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
if os.name == "nt":
    os.environ.setdefault("QT_QPA_FONTDIR", os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts"))
sys.path.insert(0, os.path.dirname(__file__))
import _support  # noqa: E402,F401  (ROOT sys.path'e)

from PyQt6.QtCore import Qt  # noqa: E402
from PyQt6.QtGui import QKeyEvent  # noqa: E402
from PyQt6.QtWidgets import QApplication  # noqa: E402

from src.core.app_info import VERSION  # noqa: E402
from src.gui import main_window as mw  # noqa: E402
from src.gui.message_box import MessageBox  # noqa: E402
from src.gui.update_dialog import UpdateDialog  # noqa: E402
from src.utils.theme_manager import ThemeManager  # noqa: E402
from src.utils.update_installer import UpdateInstaller  # noqa: E402
from test_update_flow import SHA, URL, FakeDownload, ModalGuard, QuietWindow, _memory_config, destroy  # noqa: E402

PKG = "C:/Temp/MediaCompressor_Update.pkg"
DONE = {"cancelled": False, "ok": 1, "skip": 0, "fail": 0}
STOPPED = {"cancelled": True, "ok": 0, "skip": 0, "fail": 0}


def _visible(dialog) -> set[str]:
    names = ("cancel_btn", "later_btn", "close_btn", "now_btn", "update_btn", "busy_line", "progress_bar",
             "status_label", "error_box")
    return {n for n in names if getattr(dialog, n).isVisible()}


# --------------------------------------------------------------------------------------------------- pencere
class BusyDialogTests(ModalGuard, unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.app = QApplication.instance() or QApplication([])

    def _dialog(self, lang="tr", mandatory=False):
        dialog = UpdateDialog("1.2.3", "<p>Notlar</p>", mandatory, None, lang=lang, size=1_000_000)
        self.addCleanup(lambda d=dialog: (d.setModal(False), d.hide(), destroy(d)))
        self.now_requests = 0

        def _now():
            self.now_requests += 1

        dialog.install_now_requested.connect(_now)
        dialog.show()
        self.app.processEvents()
        return dialog

    def test_idle_dialog_is_exactly_as_before(self) -> None:
        dialog = self._dialog()
        self.assertEqual(_visible(dialog), {"later_btn", "update_btn"})
        self.assertEqual((dialog.later_btn.text(), dialog.update_btn.text()), ("Daha Sonra", "Şimdi Güncelle"))

    def test_busy_dialog_offers_update_when_done_as_primary_and_update_now_beside_it(self) -> None:
        dialog = self._dialog()
        dialog.set_busy(True)
        self.app.processEvents()
        self.assertEqual(_visible(dialog), {"later_btn", "now_btn", "update_btn", "busy_line"})
        self.assertEqual(dialog.update_btn.text(), "İş Bitince Güncelle")
        self.assertEqual(dialog.now_btn.text(), "Şimdi Güncelle")
        self.assertEqual(dialog.busy_line.text(), "Sıkıştırma sürüyor: güncelleme iş bitince kurulur.")
        self.assertTrue(dialog.update_btn.isDefault(), "Enter = güvenli seçenek (iş bitince)")
        self.assertFalse(dialog.now_btn.autoDefault())
        self.assertLess(dialog.later_btn.geometry().right(), dialog.now_btn.geometry().left())
        self.assertLess(dialog.now_btn.geometry().right(), dialog.update_btn.geometry().left(), "birincil en sağda")
        dialog.set_busy(False)  # iş bitti: canlı olarak eski hâline döner
        self.app.processEvents()
        self.assertEqual(_visible(dialog), {"later_btn", "update_btn"})
        self.assertEqual(dialog.update_btn.text(), "Şimdi Güncelle")

    def test_busy_states_downloading_waiting_and_stopping(self) -> None:
        dialog = self._dialog()
        dialog.set_busy(True)
        dialog.update_btn.click()  # İş Bitince Güncelle -> indiriliyor
        self.assertEqual(dialog.state, UpdateDialog.DOWNLOADING)
        self.assertEqual(_visible(dialog), {"cancel_btn", "now_btn", "busy_line", "progress_bar"})
        dialog.show_waiting_for_job()
        self.assertEqual(_visible(dialog), {"close_btn", "now_btn", "status_label"})
        self.assertEqual(dialog.now_btn.text(), "Şimdi Kur")
        self.assertEqual(dialog.status_label.text(), "Sıkıştırma bitince kurulum başlayacak.")
        dialog.set_busy(True, stopping=True)  # "Şimdi Kur" onaylandı: sıkıştırma duruyor
        self.assertEqual(_visible(dialog), {"close_btn", "status_label"})
        self.assertEqual(dialog.status_label.text(), "Sıkıştırma durduruluyor; ardından güncelleme kurulacak.")
        dialog.show_downloading()
        self.assertEqual(dialog.busy_line.text(), "Sıkıştırma durduruluyor; ardından güncelleme kurulacak.")
        self.assertNotIn("now_btn", _visible(dialog))

    def test_update_now_button_only_asks_the_window_and_changes_nothing_itself(self) -> None:
        dialog = self._dialog()
        dialog.set_busy(True)
        dialog.now_btn.click()
        self.assertEqual(self.now_requests, 1)
        self.assertEqual(dialog.state, UpdateDialog.IDLE)
        self.assertTrue(dialog.isVisible())

    def test_error_while_busy_is_retry_without_the_secondary_button(self) -> None:
        dialog = self._dialog()
        dialog.set_busy(True)
        dialog.show_error("ağ koptu")
        self.assertEqual(_visible(dialog), {"later_btn", "update_btn", "error_box"})
        self.assertEqual(dialog.update_btn.text(), "Tekrar Dene")

    def test_mandatory_busy_dialog_has_no_later(self) -> None:
        dialog = self._dialog(mandatory=True)
        dialog.set_busy(True)
        self.assertEqual(_visible(dialog), {"now_btn", "update_btn", "busy_line"})

    def test_english_texts(self) -> None:
        dialog = self._dialog(lang="en")
        dialog.set_busy(True)
        self.assertEqual((dialog.update_btn.text(), dialog.now_btn.text()), ("Update When Done", "Update Now"))
        self.assertEqual(dialog.busy_line.text(), "Compression is running: the update installs when it finishes.")
        dialog.show_waiting_for_job()
        self.assertEqual(dialog.now_btn.text(), "Install Now")

    def test_busy_states_fit_at_the_minimum_size(self) -> None:
        dialog = self._dialog()
        dialog.set_busy(True)
        for enter in (lambda: None, dialog.show_downloading, dialog.show_waiting_for_job):
            enter()
            self.app.processEvents()
            dialog.resize(dialog.minimumSizeHint())
            self.app.processEvents()
            layout = dialog.layout()
            self.assertGreaterEqual(dialog.width(), layout.minimumSize().width())
            self.assertGreaterEqual(dialog.height(), layout.minimumSize().height())
            for button in (dialog.later_btn, dialog.now_btn, dialog.update_btn, dialog.close_btn):
                if button.isVisible():
                    self.assertGreaterEqual(button.width(), button.sizeHint().width(), button.text())


# --------------------------------------------------------------------------------------------------- ana pencere
class _Worker:
    """Süren sıkıştırma: Durdur `stop()` çağırır; iş parçacığı `finished` sinyaline dek çalışır görünür."""

    def __init__(self):
        self.running = True
        self.stops = 0

    def isRunning(self):  # noqa: N802
        return self.running

    def stop(self):
        self.stops += 1

    def wait(self, *_a):
        return True


class BusyWindowTests(ModalGuard, unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.app = QApplication.instance() or QApplication([])

    def setUp(self) -> None:
        super().setUp()
        FakeDownload.instances = []
        patches = [
            mock.patch.object(mw, "DownloadThread", FakeDownload),
            mock.patch.object(UpdateInstaller, "preflight", return_value=(True, "")),
            mock.patch.object(UpdateInstaller, "install_update", return_value=True),
            mock.patch.object(UpdateInstaller, "cleanup"),
            mock.patch.object(UpdateInstaller, "install_support", return_value=(True, "")),
        ]
        started = [p.start() for p in patches]
        self.mock_preflight, self.mock_install = started[1], started[2]
        for p in patches:
            self.addCleanup(p.stop)
        theme = ThemeManager(self.app)
        theme.apply_from_setting("dark")
        self.installer = UpdateInstaller()
        self.w = QuietWindow(_memory_config(), theme, mock.MagicMock(), self.installer)
        self.w.notifier._supports_messages = lambda: True
        self.tray = mock.MagicMock()
        self.w.tray = self.tray
        self.addCleanup(self._close)

    def _close(self):
        self.w.tray = None
        self.w.worker = None
        self.w._quitting = True
        self.w.close()
        if self.w.update_dialog is not None:
            self.w.update_dialog.setModal(False)
            self.w.update_dialog.close()
        self.app.processEvents()
        destroy(self.w)

    # ---- yardımcılar
    def _offer(self, mandatory=False, version="1.2.3"):
        self.w._on_update_available(version, URL, "<p>Yenilikler</p>", mandatory, 4_000_000, SHA)

    def _start_job(self, files=("C:/Videolar/a.mp4", "C:/Videolar/b.mp4")):
        """Sıkıştırma sürüyor: kuyruk dolu, işçi çalışıyor (gerçek iş başlatma yolu `_start_stop` ayrı sınanır)."""
        self.w.queue.set_files(list(files))
        self.worker = _Worker()
        self.w.worker = self.worker
        self.w._refresh_update_busy()

    def _finish_job(self, info=DONE, remaining=()):
        """İş bitti: bitmeyen dosyalar `remaining` dışındakiler "ok" işaretlenir; işçi sinyalden sonra hâlâ çalışabilir."""
        for path in self.w.queue.paths():
            if path not in remaining:
                self.w.queue.mark(path, "ok")
            elif info.get("cancelled") and path == remaining[0]:
                self.w.queue.mark(path, "cancel")  # durdurulan anda işlenen dosya; diğerleri "wait" kalır
        self.w._on_job_finished(info)
        self.worker.running = False

    def _open(self):
        self.w.show_pending_update()
        self.app.processEvents()
        return self.w.update_dialog

    def _chip(self) -> str:
        chip = self.w.update_wait_chip
        return chip.text() if chip.isVisibleTo(self.w) or not chip.isHidden() else ""

    # ---- durumlar
    def test_idle_window_opens_the_same_dialog_as_before(self) -> None:
        self._offer()
        dialog = self._open()
        self.assertFalse(dialog.busy)
        self.assertEqual(_visible(dialog), {"later_btn", "update_btn"})
        self.assertEqual(dialog.update_btn.text(), "Şimdi Güncelle")
        self.assertTrue(self.w.update_wait_chip.isHidden())

    def test_update_when_done_downloads_now_installs_only_after_the_job(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        self.assertTrue(dialog.busy)
        self.assertEqual(dialog.update_btn.text(), "İş Bitince Güncelle")
        dialog.update_btn.click()
        self.assertEqual(len(FakeDownload.instances), 1, "indirme hemen, arka planda başlar")
        self.assertEqual(self._chip(), "↑  Güncelleme indiriliyor · iş bitince kurulacak")
        self.installer.download_complete.emit(PKG)
        self.mock_install.assert_not_called()
        self.assertEqual(dialog.state, UpdateDialog.WAITING)
        self.assertEqual(self._chip(), "↑  Güncelleme hazır · iş bitince kurulacak")
        self.assertIn("iş bitince kurulacak", self.w.title_bar.update_btn.toolTip())
        dialog.close_btn.click()  # Kapat: kurulum yine iş bitince
        self.app.processEvents()
        self.mock_install.assert_not_called()
        self._finish_job()
        self.mock_install.assert_called_once_with(PKG, visible=False, old_version=VERSION)
        self.assertTrue(self.w.update_wait_chip.isHidden())

    def test_dialog_follows_the_job_live_while_it_is_open(self) -> None:
        self._offer()
        dialog = self._open()
        self.assertEqual(dialog.update_btn.text(), "Şimdi Güncelle")
        self._start_job()  # iş başladı (pencere açıkken)
        self.assertEqual(dialog.update_btn.text(), "İş Bitince Güncelle")
        self.assertTrue(dialog.busy_line.isVisible())
        self._finish_job()  # iş bitti: aynı pencere eski düğmelere döner
        self.assertEqual(dialog.update_btn.text(), "Şimdi Güncelle")
        self.assertEqual(_visible(dialog), {"later_btn", "update_btn"})
        self.mock_install.assert_not_called()

    def test_starting_a_job_through_the_real_start_path_marks_the_window_busy(self) -> None:
        self._offer()
        dialog = self._open()
        self.w.queue.set_files(["C:/Videolar/a.mp4"])
        settings = {"output_dir": "C:/Cikti", "sources": ["C:/Videolar/a.mp4"], "codec": "h264", "bitrate": "auto",
                    "gpu_mode": "auto"}
        self.w._install_now = True  # önceki işe verilmiş "şimdi kur" onayı yeni işi durdurmaz
        with mock.patch.object(self.w, "_collect_settings", return_value=settings), \
                mock.patch.object(self.w.ffmpeg, "is_ready", return_value=True), \
                mock.patch.object(mw, "JobWorker") as job:
            job.return_value.isRunning.return_value = True
            self.w._start_stop()
        self.assertTrue(dialog.busy)
        self.assertFalse(self.w._install_now)
        self.assertEqual(dialog.update_btn.text(), "İş Bitince Güncelle")

    def test_update_now_declined_keeps_compressing_and_changes_nothing(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=False) as ask:
            dialog.now_btn.click()
        ask.assert_called_once()
        self.assertIs(ask.call_args.args[0], dialog, "soru güncelleme penceresinin üstünde")
        self.assertEqual(self.worker.stops, 0)
        self.assertEqual(FakeDownload.instances, [])
        self.assertEqual(dialog.state, UpdateDialog.IDLE)
        self.assertTrue(dialog.now_btn.isVisible())
        self.assertFalse(self.w._install_now)

    def test_update_now_accepted_stops_the_job_then_installs_even_with_files_left(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=True):
            dialog.now_btn.click()
        self.assertEqual(self.worker.stops, 1, "Durdur ile aynı yol")
        self.assertEqual(self.w.start_btn.text(), "Durduruluyor…")
        self.assertEqual(len(FakeDownload.instances), 1)
        self.assertEqual(dialog.state, UpdateDialog.DOWNLOADING)
        self.assertTrue(dialog.stopping)
        self.assertFalse(dialog.now_btn.isVisible())
        self.assertEqual(self._chip(), "↑  Sıkıştırma durunca güncelleme kurulacak")
        self.installer.download_complete.emit(PKG)  # iş henüz durmadı
        self.mock_install.assert_not_called()
        self.assertEqual(dialog.status_label.text(), "Sıkıştırma durduruluyor; ardından güncelleme kurulacak.")
        self._finish_job(STOPPED, remaining=("C:/Videolar/b.mp4",))
        self.mock_install.assert_called_once()

    def test_update_now_accepted_when_the_download_ends_after_the_job_stopped(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=True):
            dialog.now_btn.click()
        self._finish_job(STOPPED, remaining=("C:/Videolar/b.mp4",))
        self.mock_install.assert_not_called()
        self.installer.download_complete.emit(PKG)
        self.mock_install.assert_called_once()

    def test_install_now_from_the_waiting_state_uses_the_downloaded_package(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        dialog.update_btn.click()
        self.installer.download_complete.emit(PKG)
        self.assertEqual(dialog.now_btn.text(), "Şimdi Kur")
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=True):
            dialog.now_btn.click()
        self.assertEqual(self.worker.stops, 1)
        self.mock_install.assert_not_called()
        self._finish_job(STOPPED, remaining=("C:/Videolar/b.mp4",))
        self.mock_install.assert_called_once()
        self.assertEqual(len(FakeDownload.instances), 1, "yeniden indirilmez")

    def test_update_now_is_not_asked_when_the_app_cannot_install(self) -> None:
        self.mock_preflight.return_value = (False, "Uygulamanın bulunduğu klasöre yazılamıyor (C:/X).")
        self._offer()
        self._start_job()
        dialog = self._open()
        with mock.patch.object(self.w, "_confirm_stop_for_update") as ask:
            dialog.now_btn.click()
        ask.assert_not_called()
        self.assertEqual(self.worker.stops, 0, "kurulamayacak güncelleme için iş durdurulmaz")
        self.assertEqual(dialog.state, UpdateDialog.ERROR)

    def test_deferred_install_waits_when_another_dialog_is_open_and_offers_a_notification(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        dialog.update_btn.click()
        self.installer.download_complete.emit(PKG)
        dialog.close_btn.click()
        self.app.processEvents()
        with mock.patch.object(QApplication, "activeModalWidget", return_value=object()):  # ör. Ayarlar açık
            self._finish_job()
        self.mock_install.assert_not_called()
        self.assertEqual(self.w._pending_install, PKG)
        self.tray.notify.assert_called_once()
        self.assertEqual(self.tray.notify.call_args[0][0], "Güncelleme İndirildi")
        self.w._on_notification_clicked()  # tıklandı: pencere açılır, Şimdi Güncelle yeniden indirmeden kurar
        self.w.update_dialog.update_btn.click()
        self.mock_install.assert_called_once()
        self.assertEqual(len(FakeDownload.instances), 1)

    def test_stopped_job_with_files_left_does_not_restart_and_the_open_dialog_offers_update_now(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        dialog.update_btn.click()
        self.installer.download_complete.emit(PKG)
        self._finish_job(STOPPED, remaining=("C:/Videolar/b.mp4",))
        self.mock_install.assert_not_called()
        self.assertEqual(dialog.state, UpdateDialog.IDLE)
        self.assertEqual(dialog.update_btn.text(), "Şimdi Güncelle")

    def test_finished_job_with_the_dialog_open_installs_right_away(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        dialog.update_btn.click()
        self.installer.download_complete.emit(PKG)
        self._finish_job()
        self.mock_install.assert_called_once()

    def test_chip_menu_install_now_and_postpone(self) -> None:
        self._offer()
        self._start_job()
        dialog = self._open()
        dialog.update_btn.click()
        self.installer.download_complete.emit(PKG)
        dialog.close_btn.click()
        self.app.processEvents()
        menu = self.w._build_update_wait_menu()
        texts = [a.text() for a in menu.actions() if not a.isSeparator()]
        self.assertEqual(texts, ["Şimdi Kur", "Kurulumu Ertele", "Ayrıntılar"])
        postpone = [a for a in menu.actions() if a.text() == "Kurulumu Ertele"][0]
        postpone.trigger()
        self.assertTrue(self.w.update_wait_chip.isHidden())
        self._finish_job()
        self.mock_install.assert_not_called()
        self.assertEqual(self.w.pending_update_version(), "1.2.3", "↑ ve tepsi satırı kalır")
        menu.deleteLater()

    def test_chip_postpone_during_the_download_cancels_it_like_the_cancel_button(self) -> None:
        self._offer()
        self._start_job()
        self._open().update_btn.click()
        self.w.update_dialog.close()  # X: indirme arka planda sürer
        self.app.processEvents()
        with mock.patch.object(UpdateInstaller, "cancel_download") as cancel:
            self.w._postpone_waiting_install()
        cancel.assert_called_once()
        self.installer.download_complete.emit(PKG)  # geç gelen tamamlanma kurulmaz
        self._finish_job()
        self.mock_install.assert_not_called()

    def test_chip_install_now_asks_first(self) -> None:
        self._offer()
        self._start_job()
        self._open().update_btn.click()
        self.installer.download_complete.emit(PKG)
        self.w.update_dialog.close_btn.click()
        self.app.processEvents()
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=False) as ask:
            self.w._request_install_now()
        ask.assert_called_once()
        self.assertEqual(self.worker.stops, 0)
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=True):
            self.w._request_install_now()
        self.assertEqual(self.worker.stops, 1)
        self.assertNotIn("Şimdi Kur", [a.text() for a in self.w._build_update_wait_menu().actions()])

    def test_mandatory_chip_menu_has_no_postpone(self) -> None:
        self._start_job()
        self._offer(mandatory=True)  # iş sürerken indirilmez
        self.assertEqual(FakeDownload.instances, [])
        self.w._pending_install, self.w._pending_install_mandatory, self.w._upd_mandatory = PKG, True, True
        texts = [a.text() for a in self.w._build_update_wait_menu().actions()]
        self.assertNotIn("Kurulumu Ertele", texts)

    # ---- hiçbir yol iş sürerken kurmaz
    def test_no_install_path_installs_while_the_job_runs(self) -> None:
        self._offer()
        self._start_job()
        self.w.config.set("auto_update_install", True)
        paths = {
            "begin_install": lambda: self.w._begin_install(PKG),
            "download_complete": lambda: (setattr(self.w, "_download_wanted", True),
                                          setattr(self.w, "_upd", (URL, 1, SHA)),
                                          self.installer.download_complete.emit(PKG)),
            "start_download_with_package": lambda: (setattr(self.w, "_pending_install", PKG), self.w._start_download()),
            "auto_install_timer": self.w._try_auto_update,
            "mandatory_offer": lambda: self._offer(mandatory=True, version="1.2.4"),
            "notification_click": lambda: (setattr(self.w, "_notification_click", ("update", "", 0.0)),
                                           self.w._on_notification_clicked()),
            "title_arrow": self.w.title_bar.update_btn.click,
            "tray_row": self.w.show_pending_update,
            "update_when_done": lambda: self.w.update_dialog.update_btn.click(),
            "update_now_declined": lambda: self._declined_now(),
        }
        for name, run in paths.items():
            run()
            self.app.processEvents()
            self.mock_install.assert_not_called()
            self.assertFalse(self.w._installing, name)
        self.assertEqual(self.worker.stops, 0)

    def _declined_now(self):
        with mock.patch.object(self.w, "_confirm_stop_for_update", return_value=False):
            self.w._request_install_now()

    def test_quitting_while_busy_with_a_ready_package_does_not_install(self) -> None:
        self._offer()
        self._start_job()
        self._open().update_btn.click()
        self.installer.download_complete.emit(PKG)
        self.w.update_dialog.close_btn.click()
        self.app.processEvents()
        with mock.patch.object(mw, "shutdown_workers", return_value=[]), \
                mock.patch.object(QApplication, "quit"):
            self.w.force_quit()
        self.mock_install.assert_not_called()


class StopConfirmationBoxTests(unittest.TestCase):
    """Gerçek onay kutusu (test kancasıyla, ekranda pencere açmadan)."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.app = QApplication.instance() or QApplication([])

    def setUp(self) -> None:
        theme = ThemeManager(self.app)
        theme.apply_from_setting("light")
        with mock.patch.object(UpdateInstaller, "install_support", return_value=(True, "")):
            self.w = QuietWindow(_memory_config(), theme, mock.MagicMock(), UpdateInstaller())
        self.addCleanup(self._close)
        self.addCleanup(MessageBox.set_test_hook, None)

    def _close(self):
        self.w._quitting = True
        self.w.close()
        destroy(self.w)

    def test_text_buttons_and_safe_default(self) -> None:
        seen = {}

        def hook(box):
            seen["title"] = box.windowTitle()
            seen["text"] = box.text()
            seen["buttons"] = [b.text() for b in box.buttons()]
            seen["default"] = box.defaultButton().text()
            return None  # Esc

        MessageBox.set_test_hook(hook)
        self.assertFalse(self.w._confirm_stop_for_update(self.w))
        self.assertEqual(seen["title"], "Sıkıştırma Durdurulsun mu?")
        self.assertIn("Biten dosyalar korunur", seen["text"])
        self.assertIn("yarım kalan dosya baştan sıkıştırılır", seen["text"])
        self.assertEqual(set(seen["buttons"]), {"Durdur ve Güncelle", "Vazgeç"})
        self.assertEqual(seen["default"], "Vazgeç", "Enter / Esc işi durdurmaz")

    def test_yes_button_confirms(self) -> None:
        MessageBox.set_test_hook(lambda box: next(b for b in box.buttons() if b.text() == "Durdur ve Güncelle"))
        self.assertTrue(self.w._confirm_stop_for_update(self.w))


if __name__ == "__main__":
    unittest.main()
