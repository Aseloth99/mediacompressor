"""Ayarlar penceresi, Lumina 1.3 düzeni: her sayfaya kenar çubuğundan ulaşılır, eski ayarların hepsi yerinde ve
kaydediliyor, her ayar satırının kısa açıklaması var, sarılan açıklamalar kırpılmıyor (pencere en uzun sayfaya göre)."""

import os
import sys
import unittest
from copy import deepcopy
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
if os.name == "nt":  # offscreen platformda yazi tipi veritabani yok: gercek glifler icin (bkz. _support.py)
    os.environ.setdefault("QT_QPA_FONTDIR", os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts"))
sys.path.insert(0, os.path.dirname(__file__))
import _support  # noqa: E402,F401  (kum havuzlu profil dizinleri, proje kökü sys.path'te)

from PyQt6.QtCore import QCoreApplication  # noqa: E402
from PyQt6.QtWidgets import QApplication, QLabel  # noqa: E402

from src.gui.settings_dialog import SettingsDialog  # noqa: E402
from src.gui.settings_rows import CheckRow, SettingGroup, SettingRow  # noqa: E402
from src.utils import startup  # noqa: E402
from src.utils.config import DEFAULTS, Config  # noqa: E402
from src.utils.theme_manager import ThemeManager  # noqa: E402


def _config(**overrides) -> Config:
    cfg = object.__new__(Config)
    cfg.path, cfg._seed_path, cfg.data = "", None, deepcopy(DEFAULTS)
    cfg.save = lambda *a, **k: None
    cfg.data.update(overrides)
    return cfg


def _settle() -> None:
    for _ in range(4):
        QCoreApplication.processEvents()


class SettingsLayoutTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.app = QApplication.instance() or QApplication([])

    def _dialog(self, lang="tr", theme_name="dark", **cfg):
        theme = ThemeManager(self.app)
        theme.apply_from_setting(theme_name)
        self.addCleanup(theme.apply_from_setting, "dark")
        config = _config(language=lang, theme=theme_name, **cfg)
        dlg = SettingsDialog(config, r"C:\ffmpeg\bin\ffmpeg.exe", "NVIDIA GeForce RTX (NVENC)", None, theme=theme)
        self.addCleanup(dlg.deleteLater)
        self.addCleanup(dlg.hide)
        return dlg, config

    def test_every_page_is_reachable_from_the_sidebar(self) -> None:
        dlg, _ = self._dialog()
        dlg._prepare_geometry()
        dlg.show()
        _settle()
        self.assertEqual(len(dlg.nav_buttons), dlg.stack.count())
        for index in reversed(range(dlg.stack.count())):  # sondan başa: ilk sayfa zaten açık
            dlg.nav_buttons[index].click()
            _settle()
            self.assertEqual(dlg.stack.currentIndex(), index)
            self.assertTrue(dlg.stack.widget(index).isVisible(), index)
            self.assertEqual([b.isChecked() for b in dlg.nav_buttons],
                             [i == index for i in range(dlg.stack.count())])
        self.assertEqual(dlg.stack.currentIndex(), 0)

    def test_every_setting_is_on_its_page(self) -> None:
        dlg, _ = self._dialog()
        pages = {
            dlg.PAGE_GENERAL: (dlg.lang_combo, dlg.start_win, dlg.notify, dlg.gpu_label, dlg.ffmpeg_label),
            dlg.PAGE_APPEARANCE: (dlg.theme_combo, dlg.accent_label, *dlg._accent_btns.values()),
            dlg.PAGE_ABOUT: (dlg.auto_update, dlg.auto_install, dlg.check_btn, dlg.update_status,
                             dlg.update_open_btn, dlg.hero, dlg.link_site),
        }
        for index, widgets in pages.items():
            for widget in widgets:
                self.assertTrue(dlg.stack.widget(index).isAncestorOf(widget), (index, widget))
        self.assertEqual(len(dlg._accent_btns), 10)
        self.assertEqual(dlg.gpu_label.text(), "NVIDIA GeForce RTX (NVENC)")
        self.assertEqual(dlg.ffmpeg_label.text(), r"C:\ffmpeg\bin\ffmpeg.exe")

    def test_every_setting_still_saves_to_its_old_key(self) -> None:
        dlg, config = self._dialog(accent="cyan", start_with_windows=False, show_notifications=True,
                                   auto_update_check=True, auto_update_install=True)
        dlg.theme_combo.setCurrentIndex(2)
        dlg._accent_btns["rose"].click()
        dlg.lang_combo.setCurrentIndex(dlg.lang_combo.findData("en"))
        dlg.start_win.setChecked(True)
        dlg.notify.setChecked(False)
        dlg.auto_install.setChecked(False)
        dlg.auto_update.setChecked(False)
        with mock.patch.object(startup, "add_to_startup") as add, mock.patch.object(startup, "remove_from_startup"):
            dlg._save()
        add.assert_called_once_with(minimized=True)
        expected = {"theme": "light", "accent": "rose", "language": "en", "start_with_windows": True,
                    "show_notifications": False, "auto_update_check": False, "auto_update_install": False}
        self.assertEqual({key: config.data[key] for key in expected}, expected)

    def test_every_row_has_a_short_description_and_an_icon(self) -> None:
        for lang in ("tr", "en"):
            dlg, _ = self._dialog(lang)
            rows = [row for group in dlg.findChildren(SettingGroup) if group is not dlg.features for row in group.rows]
            self.assertGreaterEqual(len(rows), 9)
            for row in rows:
                if isinstance(row, CheckRow):
                    if row.checkbox is dlg.auto_update:
                        continue  # iki güncelleme kutusunun ortak açıklaması "Otomatik Kur" satırında
                    self.assertTrue(row.lbl_desc and row.lbl_desc.text().strip(), (lang, row.checkbox.text()))
                elif isinstance(row, SettingRow):
                    self.assertTrue(row.lbl_desc and row.lbl_desc.text().strip(), (lang, row.lbl_title.text()))
                    pixmap = row.icon_label.pixmap()
                    self.assertFalse(pixmap is None or pixmap.isNull(), (lang, row.lbl_title.text()))

    def test_wrapped_descriptions_are_not_clipped_on_any_page(self) -> None:
        for lang in ("tr", "en"):
            for theme_name in ("dark", "light"):
                dlg, _ = self._dialog(lang, theme_name)
                dlg._prepare_geometry()
                dlg.show()
                for index in range(dlg.stack.count()):
                    dlg._switch_tab(index)
                    _settle()
                    for label in dlg.stack.widget(index).findChildren(QLabel):
                        if label.isVisible() and label.wordWrap() and label.text():
                            self.assertGreaterEqual(label.height(), label.heightForWidth(label.width()),
                                                    (lang, theme_name, index, label.text()))
                dlg.hide()

    def test_cancel_restores_the_previewed_appearance(self) -> None:
        dlg, _ = self._dialog(accent="cyan")
        with mock.patch.object(dlg.theme, "apply_from_setting") as apply:
            dlg.theme_combo.setCurrentIndex(2)
            dlg.reject()
        self.assertEqual(apply.call_args_list[-1].args, ("dark", "cyan"))


if __name__ == "__main__":
    unittest.main()
