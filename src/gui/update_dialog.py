"""Güncelleme penceresi: sürüm, boyut, sürüm notları -> indirme -> kurulum; hata pencerede satır içi gösterilir.

Ortak şablon (dört uygulamada aynı): başlık "{Uygulama} Sürüm {v} Mevcut", sürüm satırı, boyut, "Sürüm Notları" başlığı
ve notlar; düğmeler sağa yaslı, birincil düğme (Şimdi Güncelle / Tekrar Dene) EN SAĞDA, İptal / Daha Sonra / Kapat
hemen solunda.

Durumlar: IDLE (Daha Sonra / Şimdi Güncelle) -> DOWNLOADING (ilerleme + hız + İptal) -> INSTALLING (Kuruluyor…) ya da
WAITING (sıkıştırma sürüyor, bitince kurulacak); hata olursa ERROR (kırmızı satır + Tekrar dene), pencere AÇIK kalır.
İndirme sürerken Esc/X pencereyi kapatır, indirme arka planda sürer (yalnızca İptal düğmesi iptal eder); kurulum
başladıktan sonra pencere kapatılamaz.

Sıkıştırma sürerken (``set_busy``) pencere canlı olarak değişir: birincil düğme "İş Bitince Güncelle" olur (indirir, iş
bitince kurar), yanında ikincil "Şimdi Güncelle" çıkar (``install_now_requested``: ana pencere önce sıkıştırmayı
durdurmayı sorar), üstte "Sıkıştırma sürüyor…" satırı görünür. Paket inmiş ve iş bekleniyorsa (WAITING) ikincil düğme
"Şimdi Kur"dur. İş yokken pencere eskisi gibidir: Daha Sonra · Şimdi Güncelle.
"""

from PyQt6.QtCore import Qt, pyqtSignal
from PyQt6.QtWidgets import (
    QFrame, QHBoxLayout, QLabel, QProgressBar, QPushButton, QSizePolicy, QTextEdit, QVBoxLayout,
)

from ..core.app_info import VERSION
from ..utils.helpers import format_bytes, format_speed
from ..utils.locales import get_app_name, t
from .chrome_dialog import ChromeDialog
from .smooth_progress import SmoothProgressBar


def _set_notes(box, notes: str, default: str) -> None:
    """Sürüm notları HTML ise HTML olarak, düz metinse satır sonları korunarak gösterilir (setHtml satırları birleştirirdi)."""
    import re

    from PyQt6.QtCore import Qt as _Qt
    text = notes or ""
    # PyQt6 Qt.mightBeRichText'i ad alanına yalnızca bazı yükleme sıralarında ekliyor (testlerde
    # AttributeError); yoksa aynı kaba kontrol: metinde bir HTML etiketi var mı.
    might_be_rich = getattr(_Qt, "mightBeRichText", None)
    if not text.strip():
        box.setHtml(default)
    elif might_be_rich(text) if might_be_rich else re.search(r"</?[A-Za-z][\w-]*(\s[^<>]*)?/?>", text):
        box.setHtml(text)
    else:
        box.setPlainText(text)


class UpdateDialog(ChromeDialog):
    IDLE = "idle"
    DOWNLOADING = "downloading"
    WAITING = "waiting"      # indirildi; sıkıştırma bitince kurulacak
    INSTALLING = "installing"
    ERROR = "error"

    update_accepted = pyqtSignal()   # Şimdi Güncelle / Tekrar dene
    update_deferred = pyqtSignal()   # Daha Sonra (ya da pencereyi kapatma)
    update_cancelled = pyqtSignal()  # indirme sürerken İptal (yalnızca düğme)
    # İndirme sürerken Esc / X: pencere kapanır, indirme arka planda sürer (bitince kurulur). Eskiden bu da iptaldi;
    # kullanıcı pencereyi kapatınca indirmenin kesildiğini fark etti.
    update_backgrounded = pyqtSignal()
    # İş sürerken ikincil "Şimdi Güncelle" / "Şimdi Kur": ana pencere onay sorar, evetse işi durdurup kurar.
    install_now_requested = pyqtSignal()

    def __init__(
        self, version: str, release_notes: str, is_mandatory: bool = False,
        parent=None, lang: str = "tr", size: int = 0,
    ):
        super().__init__(parent)
        self.lang = lang
        self.version = version
        self.is_mandatory = is_mandatory
        self.state = self.IDLE
        self._cancel_requested = False
        self.busy = False       # sıkıştırma sürüyor (ana pencere set_busy ile canlı bildirir)
        self.stopping = False   # kullanıcı "Şimdi Güncelle"yi onayladı: sıkıştırma duruyor, ardından kurulacak
        self.setWindowTitle(t("update_dialog_title", self.lang))
        self.setMinimumWidth(520)  # yükseklik yerleşimden gelir: sabit asgari yükseklik hata/notlar uzayınca kırpardı
        self.resize(560, 500)
        self.setModal(True)

        layout = QVBoxLayout(self.body_host)
        layout.setSpacing(12)
        layout.setContentsMargins(20, 20, 20, 20)

        self.title = QLabel(t("update_available_title", self.lang).format(
            app=get_app_name(self.lang), version=str(version).lstrip("vV")))
        self.title.setObjectName("dialog_header")
        self.title.setWordWrap(True)
        layout.addWidget(self.title)

        self.version_line = QLabel(t("update_version_line", self.lang).format(f"v{VERSION}", f"v{version}"))
        self.version_line.setWordWrap(True)
        layout.addWidget(self.version_line)

        self.size_line = QLabel()
        self.size_line.setObjectName("hint_label")
        self.size_line.setWordWrap(True)
        try:
            size = int(size or 0)
        except (TypeError, ValueError):
            size = 0
        if size > 0:
            self.size_line.setText(t("update_size_line", self.lang).format(size=format_bytes(size)))
        self.size_line.setVisible(size > 0)
        layout.addWidget(self.size_line)

        self.notes_label = QLabel(t("update_notes", self.lang))
        self.notes_label.setObjectName("section_header")
        layout.addWidget(self.notes_label)

        self.notes = QTextEdit()
        self.notes.setReadOnly(True)
        self.notes.setMinimumHeight(110)
        _set_notes(self.notes, release_notes, t("update_notes_default", self.lang))
        layout.addWidget(self.notes, 1)

        # İş sürerken: "Sıkıştırma sürüyor: güncelleme iş bitince kurulur." (ya da "durduruluyor…")
        self.busy_line = QLabel()
        self.busy_line.setObjectName("update_busy_line")
        self.busy_line.setWordWrap(True)
        self.busy_line.setVisible(False)
        layout.addWidget(self.busy_line)

        self.progress_bar = SmoothProgressBar()
        self.progress_bar.setMinimumHeight(18)
        self.progress_bar.setFormat(t("pct", self.lang).format("%p"))  # the bar and the line under it alike: "%41" in Turkish, "41%" in English
        self.progress_bar.setVisible(False)
        layout.addWidget(self.progress_bar)
        self.progress_label = QLabel()
        self.progress_label.setVisible(False)
        self.progress_label.setWordWrap(True)
        self.progress_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        layout.addWidget(self.progress_label)
        self.background_hint = QLabel(t("update_background_hint", self.lang))
        self.background_hint.setObjectName("hint_label")
        self.background_hint.setVisible(False)  # yalnızca indirme sürerken
        self.background_hint.setWordWrap(True)
        self.background_hint.setAlignment(Qt.AlignmentFlag.AlignCenter)
        layout.addWidget(self.background_hint)
        self.status_label = QLabel()
        self.status_label.setVisible(False)
        self.status_label.setWordWrap(True)
        self.status_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        layout.addWidget(self.status_label)

        # Satır içi hata: QMessageBox yok; çerçeve kenarlığı çizer, boşluğu yerleşim verir (sarmalı etiket kırpılmasın).
        self.error_box = QFrame()
        self.error_box.setObjectName("update_error_box")
        error_row = QVBoxLayout(self.error_box)
        error_row.setContentsMargins(12, 10, 12, 10)
        self.error_label = QLabel()
        self.error_label.setObjectName("banner_error")
        self.error_label.setWordWrap(True)
        self.error_label.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
        self.error_label.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Minimum)
        error_row.addWidget(self.error_label)
        self.error_box.setVisible(False)
        layout.addWidget(self.error_box)

        # Düğme sırası sabit: boşluk · İptal / Daha Sonra / Kapat · birincil (en sağda). İptal eskiden en soldaydı.
        buttons = QHBoxLayout()
        buttons.addStretch()
        self.cancel_btn = QPushButton(t("cancel", self.lang))
        self.cancel_btn.setAutoDefault(False)
        self.cancel_btn.clicked.connect(self._on_cancel)
        buttons.addWidget(self.cancel_btn)
        self.later_btn = QPushButton(t("update_later", self.lang))
        self.later_btn.setAutoDefault(False)
        self.later_btn.clicked.connect(self.reject)
        buttons.addWidget(self.later_btn)
        self.close_btn = QPushButton(t("update_close", self.lang))
        self.close_btn.setAutoDefault(False)
        self.close_btn.clicked.connect(self.reject)
        buttons.addWidget(self.close_btn)
        # İkincil: yalnızca iş sürerken ("Şimdi Güncelle" / paket hazırsa "Şimdi Kur"); birincilin hemen solunda
        self.now_btn = QPushButton(t("update_now", self.lang))
        self.now_btn.setAutoDefault(False)
        self.now_btn.clicked.connect(self._on_install_now)
        buttons.addWidget(self.now_btn)
        self.update_btn = QPushButton(t("update_now", self.lang))
        self.update_btn.setProperty("class", "primary")
        self.update_btn.setDefault(True)
        self.update_btn.clicked.connect(self._on_update)
        buttons.addWidget(self.update_btn)
        layout.addLayout(buttons)

        self._set_state(self.IDLE)

    # ------------------------------------------------------------------ durumlar
    def _set_state(self, state: str) -> None:
        self.state = state
        idle, error = state == self.IDLE, state == self.ERROR
        downloading, waiting = state == self.DOWNLOADING, state == self.WAITING
        busy = self.busy and state != self.INSTALLING
        self.cancel_btn.setVisible(downloading)
        self.later_btn.setVisible((idle or error) and not self.is_mandatory)
        self.update_btn.setVisible(idle or error)
        if error:
            self.update_btn.setText(t("update_retry", self.lang))
        else:
            self.update_btn.setText(t("update_after_job" if busy else "update_now", self.lang))
        self.close_btn.setVisible(waiting)
        # İkincil "Şimdi Güncelle" / "Şimdi Kur": iş sürerken ve henüz onaylanmamışken (durduruluyorsa yok)
        self.now_btn.setVisible(busy and not self.stopping and (idle or downloading or waiting))
        self.now_btn.setText(t("update_install_now" if waiting else "update_now", self.lang))
        if waiting:
            self.status_label.setText(t("update_stopping_line" if self.stopping else "msg_install_after_done", self.lang))
        self.busy_line.setText(t("update_stopping_line" if self.stopping else "update_busy_line", self.lang))
        self.busy_line.setVisible(busy and (idle or downloading))
        self.progress_bar.setVisible(downloading)
        self.progress_label.setVisible(downloading)
        self.background_hint.setVisible(downloading)
        self.status_label.setVisible(state in (self.INSTALLING, self.WAITING))
        self.error_box.setVisible(error)

    def set_busy(self, busy: bool, stopping: bool = False) -> None:
        """Sıkıştırma başladı/bitti (ya da durduruluyor): düğmeler ve bilgi satırı canlı değişir, durum aynı kalır."""
        busy, stopping = bool(busy), bool(busy and stopping)
        if (busy, stopping) == (self.busy, self.stopping):
            return
        self.busy, self.stopping = busy, stopping
        self._set_state(self.state)

    def _on_update(self):
        self.show_downloading()
        self.update_accepted.emit()  # ana pencere reddederse (ön denetim) show_error ile durumu değiştirir

    def show_downloading(self) -> None:
        self._cancel_requested = False
        self.progress_bar.setRange(0, 0)  # ilk ilerleme gelene dek belirsiz
        self.progress_label.setText(t("update_downloading", self.lang))
        self._set_state(self.DOWNLOADING)

    def show_installing(self) -> None:
        self.status_label.setText(t("update_installing", self.lang))
        self._set_state(self.INSTALLING)

    def show_waiting_for_job(self) -> None:
        """Paket hazır, iş bitince kurulacak: Kapat (kurulum yine iş bitince) · iş sürüyorsa "Şimdi Kur"."""
        self._set_state(self.WAITING)
        self.close_btn.setFocus()

    def show_ready(self) -> None:
        """Paket indirildi ama kurulum otomatik başlamayacak (iş durduruldu, kuyrukta dosya kaldı): kullanıcı "Şimdi
        Güncelle" ile (yeniden indirmeden) kurabilir ya da "Daha Sonra" diyebilir; pencere çıkışsız kalmaz."""
        self.busy = self.stopping = False
        self._set_state(self.IDLE)
        self.update_btn.setFocus()

    def show_error(self, message: str) -> None:
        self.error_label.setText(t("update_failed_inline", self.lang).format(error=message))
        self._set_state(self.ERROR)
        self.update_btn.setFocus()

    def update_download_progress(self, downloaded, total, speed_mbps: float):
        if self.state != self.DOWNLOADING:
            return
        speed = format_speed(speed_mbps) if speed_mbps > 0 else ""
        if total and total > 0:
            percent = min(int((downloaded / total) * 100), 100)
            self.progress_bar.setRange(0, 100)
            self.progress_bar.setValue(percent)
            text = f"{format_bytes(downloaded)} / {format_bytes(total)} ({t('pct', self.lang).format(percent)})"
        else:
            self.progress_bar.setRange(0, 0)
            text = t("update_downloaded_bytes", self.lang).format(format_bytes(downloaded))
        if speed:
            text += f" — {speed}"
        self.progress_label.setText(text)

    def _on_install_now(self):
        """İkincil "Şimdi Güncelle" / "Şimdi Kur": yalnızca sorar; durumu uygulama değiştirir (Vazgeç denirse aynı kalır)."""
        self.install_now_requested.emit()

    def _on_cancel(self):
        """İptal düğmesi (yalnızca indirme sürerken görünür): indirmeyi durdurur ve kapatır."""
        self._cancel_requested = True
        self.reject()

    def reject(self):
        """Esc / X / Daha Sonra / İptal. Kurulum başladıysa kapanmaz. İndirme sürerken yalnızca İptal düğmesi iptal eder;
        Esc / X pencereyi kapatır, indirme arka planda sürer ve bitince kurulur (kullanıcı "Şimdi Güncelle" demişti)."""
        if self.state == self.INSTALLING:
            return
        if self.state == self.DOWNLOADING:
            if self._cancel_requested:
                self.update_cancelled.emit()
            else:
                self.update_backgrounded.emit()
        elif self.state in (self.IDLE, self.ERROR) and not self.is_mandatory:
            self.update_deferred.emit()
        super().reject()
