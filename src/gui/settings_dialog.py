"""Ayarlar penceresi (özel başlık çubuklu; Lumina 1.3 düzeni).

Solda tek renk çizgi simgeli sekmeler (Genel, Görünüm, Hakkında) ve altta sürüm; sağda sayfalar. Her sayfa bir başlık ve
gruplanmış satırlardan oluşur (Windows 11 Ayarlar düzeni): solda simge ya da onay kutusu, ortada başlık ve kısa
açıklama, sağda kontrol. Yapı taşları `settings_rows` / `settings_icons` (beş uygulamada aynı düzen). Tema ve renk
canlı önizlenir; Kaydet kalıcı yapar, İptal/Esc/✕ eski görünüme döndürür.
"""

from PyQt6.QtCore import QSize, Qt, QTimer
from PyQt6.QtGui import QIcon
from PyQt6.QtWidgets import (
    QButtonGroup, QCheckBox, QComboBox, QFrame, QHBoxLayout, QLabel, QPushButton, QStackedWidget, QVBoxLayout,
)

from ..core.app_info import VERSION
from ..utils import send_to, startup
from ..utils.config import Config
from ..utils.helpers import resource_path
from ..utils.locales import AUTO_LANGUAGE, create_language_icon, get_active_language, get_app_name, language_choices, t
from ..utils.remote_notice import SITE_URL
from ..utils.theme_manager import ACCENTS, DEFAULT_ACCENT, _nav_colors, accent_label, fit_text_widgets
from .chrome_dialog import ChromeDialog
from .message_box import MessageBox, current_palette
from .notice_bar import LinkLabel
from .settings_icons import settings_icon
from .settings_rows import (
    CONTROL_WIDTH,
    CheckRow,
    HeroCard,
    SettingGroup,
    SettingRow,
    feature_rows,
    fit_pages,
    fit_sidebar,
    make_nav_button,
    make_page,
    page_width,
)
from .update_check_ui import UpdateCheckAnimator


class SettingsDialog(ChromeDialog):
    PAGE_GENERAL, PAGE_APPEARANCE, PAGE_ABOUT = range(3)
    # (sekme adı anahtarı, simge)
    NAV = (("settings_general", "general"), ("tab_appearance", "appearance"), ("about", "about"))

    def __init__(
        self, config: Config, ffmpeg_path: str, gpu_text: str, parent=None,
        updater=None, theme=None,
    ):
        super().__init__(parent, scroll=True)
        self.config = config
        self.updater = updater
        self.theme = theme
        self.lang = get_active_language(config)
        self._prev_theme = config.get("theme", "system")
        self._prev_accent = config.get("accent", DEFAULT_ACCENT)
        self._ffmpeg_path = ffmpeg_path
        self._gpu_text = gpu_text
        self._rows: list[SettingRow] = []          # simgeli satırlar: tema değişince simgeler yeniden boyanır
        self._feature_rows: list[SettingRow] = []
        self.setWindowTitle(t("settings", self.lang))
        self.setMinimumWidth(700)  # Lumina ile aynı genişlik (kenar çubuğu + sayfa)

        outer = QVBoxLayout(self.body_host)
        outer.setContentsMargins(12, 12, 12, 14)
        outer.setSpacing(14)

        body_row = QHBoxLayout()
        body_row.setContentsMargins(0, 0, 0, 0)
        body_row.setSpacing(14)
        self.sidebar = QFrame()
        self.sidebar.setObjectName("sidebar")
        side_layout = QVBoxLayout(self.sidebar)
        side_layout.setContentsMargins(8, 8, 8, 10)
        side_layout.setSpacing(4)
        self.nav_buttons: list[QPushButton] = []
        for index, (key, _icon) in enumerate(self.NAV):
            btn = make_nav_button(t(key, self.lang), self.sidebar)
            btn.clicked.connect(lambda _=False, i=index: self._switch_tab(i))
            side_layout.addWidget(btn)
            self.nav_buttons.append(btn)
        side_layout.addStretch()
        # Kenar çubuğunun dibinde sürüm (Windows 11 Ayarlar'daki gibi; Hakkında'yı açmadan görünür)
        self.lbl_sidebar_version = QLabel(f"{get_app_name(self.lang)} {VERSION}", self.sidebar)
        self.lbl_sidebar_version.setObjectName("sidebar_version")
        self.lbl_sidebar_version.setContentsMargins(10, 0, 0, 0)
        side_layout.addWidget(self.lbl_sidebar_version)
        self._fit_sidebar()

        self.stack = QStackedWidget()
        self.stack.setObjectName("settingsStack")
        self.page_headers: list[QLabel] = []
        self.stack.addWidget(self._build_general_page())
        self.stack.addWidget(self._build_appearance_page())
        self.stack.addWidget(self._build_about_page())

        body_row.addWidget(self.sidebar)
        body_row.addWidget(self.stack, 1)
        outer.addLayout(body_row, 1)

        # Alt satır: İptal solda, ana düğme (Kaydet) en sağda
        row = QHBoxLayout()
        row.setSpacing(10)
        row.addStretch()
        save = QPushButton(t("save", self.lang))
        save.setProperty("class", "primary")
        save.clicked.connect(self._save)
        cancel = QPushButton(t("cancel", self.lang))
        cancel.clicked.connect(self.reject)
        row.addWidget(cancel)
        row.addWidget(save)
        outer.addLayout(row)

        self.nav_buttons[0].setChecked(True)
        self.stack.setCurrentIndex(0)

        if self.updater:
            self.updater.check_complete.connect(self._on_check_complete)
            self.updater.check_failed.connect(self._on_check_failed)
            self.finished.connect(self._cleanup_updater)

        self._apply_icons()
        fit_text_widgets(self)
        self.ensurePolished()  # stil sayfasındaki yazı boyları ölçümde geçerli olsun
        fit_pages(self.stack, page_width(self.minimumWidth(), self.sidebar))

    # ------------------------------------------------------------------ yapı
    def _row(self, icon: str | None, title: str, desc: str = "", control=None, control_top: bool = False) -> SettingRow:
        row = SettingRow(icon, title, desc, control, control_top=control_top)
        self._rows.append(row)
        return row

    def _page(self, title_key: str):
        page, layout, header = make_page(t(title_key, self.lang))
        self.page_headers.append(header)
        return page, layout

    def _build_general_page(self):
        page, layout = self._page("settings_general")

        self.lang_combo = QComboBox()
        self.lang_combo.setIconSize(QSize(22, 15))
        self.lang_combo.setMinimumWidth(CONTROL_WIDTH)
        for code, label in language_choices(include_auto=True, lang=self.lang):
            self.lang_combo.addItem(create_language_icon(code), label, code)
        lang_idx = self.lang_combo.findData(self.config.get("language", AUTO_LANGUAGE))
        if lang_idx >= 0:
            self.lang_combo.setCurrentIndex(lang_idx)
        lang_group = SettingGroup()
        lang_group.add(self._row("globe", t("language", self.lang), t("settings_lang_desc", self.lang), self.lang_combo))
        layout.addWidget(lang_group)

        system = SettingGroup(t("settings_system_group", self.lang))
        self.start_win = QCheckBox(t("start_at_login", self.lang))
        self.start_win.setChecked(bool(self.config.get("start_with_windows")))  # ayar anahtarı eski adıyla kalır (kayıtlı ayarlar bozulmasın)
        system.add(CheckRow(self.start_win, t("start_at_login_hint", self.lang)))
        self.notify = QCheckBox(t("show_notifications", self.lang))
        self.notify.setChecked(bool(self.config.get("show_notifications", True)))
        system.add(CheckRow(self.notify, t("show_notifications_desc", self.lang)))
        # Gezgin > Gönder > Medya Sıkıştırıcı (yalnızca Windows): seçili dosyaları tek tıkla kuyruğa ekler
        self.send_to = None
        if send_to.supported():
            self.send_to = QCheckBox(t("send_to", self.lang))
            self.send_to.setChecked(bool(self.config.get("send_to")) or send_to.installed() is not None)
            system.add(CheckRow(self.send_to, t("send_to_desc", self.lang).format(app=get_app_name(self.lang))))
        layout.addWidget(system)

        # Kodlama: GPU ve FFmpeg (yalnızca bilgi)
        encoding = SettingGroup(t("settings_encoding_group", self.lang))
        self.gpu_label = encoding.add(self._row(
            "chip", t("settings_gpu_row", self.lang), self._gpu_text or t("gpu_none_value", self.lang))).lbl_desc
        self.ffmpeg_label = encoding.add(self._row(
            "film", "FFmpeg", self._ffmpeg_path or t("ffmpeg_not_found", self.lang))).lbl_desc
        for label in (self.gpu_label, self.ffmpeg_label):
            label.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
        layout.addWidget(encoding)
        layout.addStretch(1)
        return page

    def _build_appearance_page(self):
        page, layout = self._page("tab_appearance")

        self.theme_combo = QComboBox()
        self.theme_combo.setMinimumWidth(CONTROL_WIDTH)
        self.theme_combo.addItems([
            t("theme_system", self.lang),
            t("theme_dark", self.lang),
            t("theme_light", self.lang),
        ])
        theme_map = {"system": 0, "dark": 1, "light": 2}
        self.theme_combo.setCurrentIndex(theme_map.get(self.config.get("theme", "system"), 0))
        self.theme_combo.currentIndexChanged.connect(self._preview_theme)
        group = SettingGroup()
        group.add(self._row("theme", t("theme", self.lang), t("settings_theme_desc", self.lang), self.theme_combo))

        # Renk (vurgu): 10 renk tek sırada; seçili rengin adı satırın sağında
        current_accent = self.config.get("accent", DEFAULT_ACCENT)
        if current_accent not in ACCENTS:
            current_accent = DEFAULT_ACCENT
        self.accent_label = QLabel(accent_label(current_accent, self.lang))
        self.accent_label.setObjectName("row_value")
        accent_row = group.add(self._row("accent", t("accent", self.lang), t("accent_desc", self.lang),
                                         self.accent_label, control_top=True))
        dots = QHBoxLayout()
        dots.setContentsMargins(0, 6, 0, 2)
        dots.setSpacing(8)
        self.accent_group = QButtonGroup(self)
        self.accent_group.setExclusive(True)
        self._accent_btns: dict[str, QPushButton] = {}
        for key, spec in ACCENTS.items():
            btn = QPushButton(accent_row)
            btn.setCheckable(True)
            btn.setFixedSize(28, 28)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setToolTip(
                accent_label(key, self.lang)
                + (f" {t('accent_default', self.lang)}" if key == DEFAULT_ACCENT else "")
            )
            btn.setAccessibleName(btn.toolTip())
            btn.setFocusPolicy(Qt.FocusPolicy.NoFocus)
            self._style_dot(btn, spec["accent"], key == current_accent)
            btn.setChecked(key == current_accent)
            self.accent_group.addButton(btn)
            self._accent_btns[key] = btn
            btn.clicked.connect(lambda checked, k=key: self._on_accent(k) if checked else None)
            dots.addWidget(btn)
        dots.addStretch()
        accent_row.body.addLayout(dots)
        layout.addWidget(group)
        layout.addStretch(1)
        return page

    def _build_about_page(self):
        page, layout, _header = make_page()

        # Kimlik kartı: simge, ad, sürüm, site bağlantısı
        self.hero = HeroCard(get_app_name(self.lang), t("about_version_line", self.lang).format(VERSION))
        self.link_site = self.hero.add_line(LinkLabel("macik.com.tr", SITE_URL))
        layout.addWidget(self.hero)

        # Öne çıkanlar: her satırda vurgu renginde tik
        self.features = SettingGroup(t("about_highlights", self.lang))
        lines = [line.strip().lstrip("•").strip() for line in t("about_desc", self.lang).splitlines() if line.strip()]
        self._feature_rows = feature_rows(self.features, lines)
        layout.addWidget(self.features)

        # Güncellemeler: iki kutu her uygulamada aynı ("Otomatik Kontrol Et" + "Otomatik Kur"; kur, kontrol kapalıyken pasif)
        updates = SettingGroup(t("updates", self.lang))
        self.auto_update = QCheckBox(t("auto_update_check", self.lang))
        self.auto_update.setChecked(bool(self.config.get("auto_update_check", True)))
        self.auto_update.setToolTip(t("auto_update_hint", self.lang))
        updates.add(CheckRow(self.auto_update))
        self.auto_install = QCheckBox(t("auto_update_install", self.lang))
        self.auto_install.setChecked(bool(self.config.get("auto_update_install", True)))
        self.auto_install.setToolTip(t("auto_update_hint", self.lang))
        self.auto_install.setEnabled(self.auto_update.isChecked())
        self.auto_update.toggled.connect(self.auto_install.setEnabled)
        install_row = updates.add(CheckRow(self.auto_install, t("auto_update_hint", self.lang)))
        self.update_hint = install_row.lbl_desc  # iki güncelleme kutusunda da aynı kısa ipucu

        status = QFrame()
        status.setObjectName("setting_row")
        check_row = QHBoxLayout(status)
        check_row.setContentsMargins(14, 11, 14, 11)
        check_row.setSpacing(12)
        self.check_btn = QPushButton(t("check_now", self.lang))
        self.check_btn.setProperty("class", "ghost")
        self.check_btn.clicked.connect(self._check_updates)
        check_row.addWidget(self.check_btn)
        self.update_status = QLabel(t("current_version", self.lang).format(VERSION))
        self.update_status.setObjectName("update_status")
        self.update_status.setWordWrap(True)
        check_row.addWidget(self.update_status, 1)
        # Yeni sürüm varsa durum metni yerine bu düğme görünür; güncelleme penceresini açar (tıklamak kurmaz)
        self.update_open_btn = QPushButton()
        self.update_open_btn.setProperty("class", "primary")
        self.update_open_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self.update_open_btn.clicked.connect(self._open_pending_update)
        check_row.addWidget(self.update_open_btn)
        check_row.addStretch()
        updates.add(status)
        self.update_check = UpdateCheckAnimator(self.check_btn, self.update_status, self)
        self.show_pending_update(self._pending_version())  # sessiz denetim zaten bulmuş olabilir
        layout.addWidget(updates)
        layout.addStretch(1)
        return page

    # ------------------------------------------------------------------ kenar çubuğu
    def _fit_sidebar(self):
        """Seçili sekme kalın yazılır; en uzun ad kalınken de sığsın (Lumina ile aynı hesap)."""
        fit_sidebar(self.sidebar, self.nav_buttons)

    def _switch_tab(self, index: int):
        self.stack.setCurrentIndex(index)
        for i, btn in enumerate(self.nav_buttons):
            btn.setChecked(i == index)
        self._refresh_nav_icons()

    # ------------------------------------------------------------------ renkler / simgeler
    def _colors(self) -> dict:
        try:
            return self.theme.get_palette()
        except Exception:
            return current_palette()

    def _icon_color(self) -> str:
        """Düğme simgeleri seçilen vurguya uysun (açık temada okunur koyu ton)."""
        try:
            return self.theme.get_palette()["accent_text"]
        except Exception:
            return str(current_palette().get("accent", "#00ACC1"))

    def _ring_color(self) -> str:
        """Seçili renk noktasının halkası: temanın yazı rengi (beyaz halka açık temada zeminde kayboluyordu)."""
        try:
            return str(self.theme.get_palette()["text"])
        except Exception:
            return str(current_palette()["text"])

    def _refresh_nav_icons(self) -> None:
        pal = self._colors()
        try:
            _tint, active = _nav_colors(pal)
        except Exception:
            active = pal.get("accent", "#00ACC1")
        idle = pal.get("text_muted", "#9e9e9e")
        for btn, (_key, icon) in zip(self.nav_buttons, self.NAV):
            btn.setIcon(settings_icon(icon, active if btn.isChecked() else idle))

    def _apply_icons(self) -> None:
        """Sekme, satır ve öne çıkanlar simgeleri güncel tema/vurgu renginde (tema canlı değişince de)."""
        pal = self._colors()
        self._refresh_nav_icons()
        for row in self._rows:
            row.set_icon_color(pal.get("text", "#e8e8e8"))
        accent = pal.get("accent_text", pal.get("accent", "#00ACC1"))
        for row in self._feature_rows:
            row.set_icon_color(accent)
        icon = QIcon(resource_path("assets", "icons", "app_icon.png"))
        if self.parent() is not None and not self.parent().windowIcon().isNull():
            icon = self.parent().windowIcon()
        self.hero.set_app_icon(icon)

    def _palette_refreshed(self) -> None:
        if hasattr(self, "_accent_btns"):
            self._refresh_dots()  # tema canlı değişti: halka yeni yazı rengine geçer
        if hasattr(self, "hero"):
            self._apply_icons()

    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        self._apply_icons()  # ekranın ölçeği belli: simgeler bu DPR'de keskin çizilir

    def _style_dot(self, btn: QPushButton, color: str, selected: bool):
        ring = self._ring_color() if selected else color
        btn.setStyleSheet(
            # 24 px içerik + 2 px halka = 28 px nokta (QSS'te min/max genişlik içerik kutusudur; 28 yazınca nokta 32 px oluyordu)
            f"QPushButton {{ background-color: {color}; border-radius: 14px; "
            f"border: 2px solid {ring}; padding: 0px; min-width: 24px; max-width: 24px; "
            f"min-height: 24px; max-height: 24px; }}"
        )

    def _accent_key(self) -> str:
        for key, btn in self._accent_btns.items():
            if btn.isChecked():
                return key
        return DEFAULT_ACCENT

    def _theme_key(self) -> str:
        return ["system", "dark", "light"][self.theme_combo.currentIndex()]

    def _refresh_dots(self):
        selected = self._accent_key()
        for key, btn in self._accent_btns.items():
            self._style_dot(btn, ACCENTS[key]["accent"], key == selected)
        self.accent_label.setText(accent_label(selected, self.lang))

    def _preview(self):
        if self.theme:
            self.theme.apply_from_setting(self._theme_key(), self._accent_key())
            self._refresh_dots()  # halka rengi temaya bağlı
            self._apply_icons()

    def _preview_theme(self, *_):
        self._preview()

    def _on_accent(self, key: str):
        self._refresh_dots()
        self._preview()

    def reject(self):
        if self.theme:
            self.theme.apply_from_setting(self._prev_theme, self._prev_accent)
        super().reject()

    # ------------------------------------------------------------------ güncellemeler
    def _cleanup_updater(self):
        self.update_check.cancel()
        if not self.updater:
            return
        try:
            self.updater.check_complete.disconnect(self._on_check_complete)
        except TypeError:
            pass
        try:
            self.updater.check_failed.disconnect(self._on_check_failed)
        except TypeError:
            pass

    def _check_updates(self):
        if not self.updater:
            self.update_check.finish("fail", t("updater_unavailable", self.lang))
            return
        if self.update_check.running:
            return
        self.update_check.start(t("checking", self.lang))
        self.updater.check_for_updates(show_message=True)

    def _pending_version(self) -> str:
        getter = getattr(self.parent(), "pending_update_version", None)
        return str(getter() or "") if callable(getter) else ""

    def show_pending_update(self, version: str):
        """Yeni sürüm varsa "↑ Güncelle · vX" düğmesi durum metninin yerini alır (FlexiKey'deki gibi)."""
        version = str(version or "")
        self.update_open_btn.setVisible(bool(version))
        self.update_status.setVisible(not version)
        if version:
            self.update_open_btn.setText("↑  " + t("update_pill", self.lang).format(version=version))
            self.update_open_btn.setToolTip(t("update_pill_tip", self.lang).format(version=version))

    def _open_pending_update(self):
        """Ayarlar kapanır (kaydedilmemiş değişiklikler uygulanmaz) ve güncelleme penceresi açılır: Ayarlar kalıcı
        (modal) olduğundan üstünde açılan güncelleme penceresi tıklanamazdı."""
        window = self.parent()
        self.reject()
        if window is not None and hasattr(window, "show_pending_update"):
            QTimer.singleShot(0, window.show_pending_update)

    def _on_check_complete(self, has_update: bool):
        if has_update:
            pending = self._pending_version()
            if pending:
                self.update_check.cancel()
                self.show_pending_update(pending)
                return
            self.update_check.finish("new", t("update_new_available", self.lang))
        else:
            self.update_check.finish("ok", t("up_to_date", self.lang).format(VERSION))

    def _on_check_failed(self):
        self.update_check.finish("fail", t("update_check_failed", self.lang))

    # ------------------------------------------------------------------ kaydet
    def _save(self):
        theme = self._theme_key()
        accent = self._accent_key()
        lang_choice = self.lang_combo.currentData() or AUTO_LANGUAGE
        self.config.set("theme", theme, persist=False)
        self.config.set("accent", accent, persist=False)
        self.config.set("language", lang_choice, persist=False)
        self.config.set("start_with_windows", self.start_win.isChecked(), persist=False)
        self.config.set("show_notifications", self.notify.isChecked(), persist=False)
        self.config.set("auto_update_check", self.auto_update.isChecked(), persist=False)
        self.config.set("auto_update_install", self.auto_install.isChecked(), persist=False)
        self.config.save()
        if self.start_win.isChecked():
            startup.add_to_startup(minimized=True)
        else:
            startup.remove_from_startup()
        self._apply_send_to()
        self.accept()

    def _apply_send_to(self) -> None:
        """Gönder menüsü kısayolunu seçime göre oluşturur ya da siler (adı Kaydet anındaki arayüz dilinde)."""
        if self.send_to is None:
            return
        wanted = self.send_to.isChecked()
        if wanted == (send_to.installed() is not None):  # değişiklik yok: Gönder klasörüne dokunulmaz
            self.config.set("send_to", wanted)
            return
        try:
            if wanted:
                lang = get_active_language(self.config)
                send_to.install(get_app_name(lang), "MediaCompressor.App", t("send_to_desc", lang).format(
                    app=get_app_name(lang)))
            else:
                send_to.remove()
        except Exception as exc:  # noqa: BLE001 - kısayol yazılamadı (ör. klasör kilitli): ayar kapalı kalır
            wanted = False
            MessageBox.warning(self, get_app_name(self.lang), t("send_to_failed", self.lang).format(exc))
        self.config.set("send_to", wanted)
