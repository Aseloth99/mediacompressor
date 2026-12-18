"""Medya Sıkıştırıcı"""

from __future__ import annotations

import os
import sys
import tempfile
import time

# Proje kökünü path'e ekle
ROOT = os.path.dirname(os.path.abspath(__file__))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)


def _fix_cwd():
    # Kaynak dosyalar için CWD = uygulama klasörü. Ayarlar kullanıcı dizinine yazılır.
    if getattr(sys, "frozen", False):
        os.chdir(os.path.dirname(sys.executable))
    else:
        os.chdir(ROOT)


def _dpi():
    try:
        import ctypes
        try:
            ctypes.windll.user32.SetProcessDpiAwarenessContext(-4)
        except Exception:
            try:
                ctypes.windll.shcore.SetProcessDpiAwareness(2)
            except Exception:
                ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


def _set_app_id():
    if sys.platform != "win32":
        return
    try:
        import ctypes
        set_app_id = ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID
        set_app_id.argtypes = [ctypes.c_wchar_p]
        set_app_id.restype = ctypes.HRESULT
        set_app_id("MediaCompressor.App")
    except Exception:
        pass


def _try_raise_existing(paths=()) -> bool:
    """Çalışan kopyayı öne getirir; ``paths`` (Gönder menüsünden gelen dosyalar) varsa onun kuyruğuna ekletir.
    True: öne getirildi / yollar teslim edildi (çalışan kopya onayladı)."""
    from src.core.app_info import SOCKET_NAME
    from src.utils import instance_link
    return instance_link.send(instance_link.user_socket_name(SOCKET_NAME), paths)


def _tektik():
    from src.core.app_info import VERSION
    from src.utils import tektik

    def ui():
        from src.gui.message_box import MessageBox
        from src.utils.helpers import resource_path
        return tektik.qt_ui(MessageBox, "MediaCompressor", resource_path("assets", "icons", "app_icon.png"))

    from src.utils import send_to

    # Kaldırırken Gönder menüsündeki kısayol da silinir (Katılımsız kurulumun kendi kısayolları gibi).
    return tektik.handle(sys.argv, "MediaCompressor", VERSION, "MediaCompressor.App", ui, cleanup=send_to.remove)


def main():
    # Komut satırı (betikler ve yapay zekâ için): `MediaCompressor.exe --cli <komut>`. Her şeyden ÖNCE çalışır (çökme
    # günlüğü, çalışma klasörü değişimi, Katılımsız kurulum, güncelleme denemesi, tek kopya kilidi ve QApplication'dan
    # önce): pencere, tepsi, bildirim, güncelleme denetimi ve Açılışta Başlat yok; program açıkken de çalışır.
    if len(sys.argv) > 1 and sys.argv[1] == "--cli":
        from src import cli
        return cli.main(sys.argv[2:])

    from src.utils.crashlog import install_crash_log
    install_crash_log()

    _fix_cwd()

    # Güncelleme sonrası yeniden başlatma (`--wait-pid`): önceki süreç çıkana kadar bekle; tek kopya kilidi ve tepsi
    # simgesi çakışmasın. Kilit/QApplication'dan ÖNCE olmalı.
    from src.utils import self_update
    self_update.wait_for_previous_instance(sys.argv)
    frozen = bool(getattr(sys, "frozen", False))
    updated_from = self_update.updated_from(sys.argv)
    show_window = self_update.wants_window(sys.argv)
    started_at = time.monotonic()

    # Oturum açılışındaki `--minimized` kabuğun (tepsi) hazır olmasını bekler; güncelleme yeniden başlatmasında gerekmez.
    if "--minimized" in sys.argv and not self_update.flag_value(sys.argv, "--wait-pid"):
        time.sleep(2)
    if sys.platform == "win32":
        _dpi()
        _set_app_id()
    # Katılımsız kurulum: adında "Katılımsız" geçen exe kendini kurup kurulu kopyayı açar; "--kaldir" kurulu kopyayı kaldırır.
    tektik_code = _tektik()
    if tektik_code is not None:
        return tektik_code

    from PyQt6.QtCore import Qt, QLockFile, QTimer
    from PyQt6.QtGui import QIcon
    from PyQt6.QtWidgets import QApplication

    QApplication.setHighDpiScaleFactorRoundingPolicy(
        Qt.HighDpiScaleFactorRoundingPolicy.PassThrough
    )

    from src.core.app_info import APP_NAME, LOCK_NAME, ORGANIZATION, SOCKET_NAME, VERSION
    from src.gui.main_window import MainWindow
    from src.utils.config import Config
    from src.utils.helpers import resource_path
    from src.utils.logger import log_info
    from src.utils.startup import is_in_startup, update_startup_path_if_needed
    from src.utils.theme_manager import DEFAULT_ACCENT, ThemeManager
    from src.utils.update_installer import UpdateInstaller
    from src.utils.updater import UpdateChecker

    from src.utils import instance_message
    # Gezgin > Gönder > Medya Sıkıştırıcı: seçili dosya/klasörler argüman olarak gelir (bkz. utils/send_to.py)
    external = instance_message.external_paths(sys.argv)

    lock_path = os.path.join(tempfile.gettempdir(), LOCK_NAME)
    lock = QLockFile(lock_path)
    lock.setStaleLockTime(10000)
    if not lock.tryLock(100):
        if _try_raise_existing(external):
            return 0
        lock.removeStaleLockFile()
        if not lock.tryLock(100):
            if external:
                # Çalışan kopya yanıt vermedi: Gönder menüsünden gelen dosyalar eklenemedi (sessizce kaybolmasın).
                log_info(f"Gönder: {len(external)} öğe çalışan kopyaya iletilemedi")
                return 1
            return 0  # çalışan kopya öne alınamadı: kutu açmadan sessizce çık (ikinci başlatma kullanıcıyı bölmesin)

    # Güncellemeden sonraki ilk açılışlar "deneme"dir: yeni sürüm iki kez açılışta ölürse eskisi geri gelir. Tek kopya
    # kilidi alındıktan SONRA çalışır: kilide takılıp çıkan ikinci başlatmalar (çift tık) "açılış" sayılıp ÇALIŞAN
    # sağlam yeni sürümü geri aldırmasın.
    if frozen and self_update.startup_guard(sys.executable, VERSION, self_update.keep_dir()) == self_update.Guard.ROLLED_BACK:
        log_info("Yeni sürüm açılışta çalışmadı: önceki sürüm geri getirildi ve yeniden başlatılıyor")
        lock.unlock()  # eski sürüm kilidi alabilsin
        try:
            self_update.spawn(sys.executable, ["--minimized"])
        except self_update.PackageError as exc:
            log_info(f"Önceki sürüm başlatılamadı: {exc}")
        return 0

    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    app.setApplicationName(APP_NAME)
    app.setApplicationVersion(VERSION)
    app.setOrganizationName(ORGANIZATION)
    for effect in (
        Qt.UIEffect.UI_AnimateCombo,
        Qt.UIEffect.UI_AnimateMenu,
        Qt.UIEffect.UI_FadeMenu,
        Qt.UIEffect.UI_AnimateTooltip,
    ):
        app.setEffectEnabled(effect, False)
    icon_path = resource_path("assets", "icons", "app_icon.png")
    if os.path.exists(icon_path):
        app.setWindowIcon(QIcon(icon_path))

    from src.utils import instance_link
    server = instance_link.listen(instance_link.user_socket_name(SOCKET_NAME))

    config = Config()
    theme = ThemeManager(app)
    theme.apply_from_setting(config.get("theme", "system"), config.get("accent", DEFAULT_ACCENT))

    if config.get("start_with_windows") or is_in_startup():
        update_startup_path_if_needed(minimized=True)
    if config.get("send_to"):
        # Program taşındıysa (ya da Katılımsız kurulumla yeri değiştiyse) Gönder kısayolu bu kopyaya çevrilir.
        try:
            from src.utils import send_to
            from src.utils.locales import get_active_language, get_app_name
            send_to.refresh(get_app_name(get_active_language(config)), "MediaCompressor.App")
        except Exception as exc:  # noqa: BLE001 - kısayol yenilenemese de program açılır
            log_info(f"Gönder kısayolu yenilenemedi: {exc}")

    updater = UpdateChecker(config)
    installer = UpdateInstaller()
    if frozen:
        # Yeni sürüm kendini kanıtlayınca (60 sn çalıştı ya da temiz çıktı) güncellemenin sakladığı önceki sürüm ve yan
        # dosyalar silinir. Kendini güncelleyip çıkan süreç bunu YAPMAZ: yan dosyalar yeni sürümün denemesine aittir.
        # O an başka bir programın tuttuğu dosya (ör. antivirüs taraması) dakikada bir, en çok 30 kez yeniden denenir.
        exe_path = sys.executable

        def _confirm_healthy(tries_left: int = 30):
            if not installer.relaunching:
                if not self_update.confirm_healthy(exe_path, self_update.keep_dir()) and tries_left > 1:
                    QTimer.singleShot(60_000, lambda: _confirm_healthy(tries_left - 1))

        QTimer.singleShot(self_update.HEALTHY_AFTER_SECONDS * 1000, _confirm_healthy)
        app.aboutToQuit.connect(lambda: _confirm_healthy() if time.monotonic() - started_at >= 10 else None)
    window = MainWindow(config, theme, updater, installer)

    # İkinci başlatma: pencere öne gelir; Gönder menüsünden gelen yollar kuyruğa eklenir (ileti onaylanır).
    instance_link.serve(server, lambda: window.raise_requested.emit(), lambda paths: window.paths_received.emit(paths))

    # `--show-window`: güncelleme öncesi pencere açıktı, yeni sürüm de açık başlar ("simge durumunda başlat"ı geçersiz kılar).
    QTimer.singleShot(0, window._restore_pending_external)  # önceki açılışta eklenemeyen Gönder öğeleri
    if external:
        window.show()
        QTimer.singleShot(0, lambda: window.add_external_paths(external))
    elif "--minimized" in sys.argv and not show_window:
        if window._ensure_tray():
            window.hide()
        else:
            window.showMinimized()  # sistem tepsisi yok: pencere gizlenirse kullanıcı ona ulaşamaz
    else:
        window.show()

    if updated_from is not None:
        QTimer.singleShot(1500, lambda: window.show_updated_notice(updated_from))
    QTimer.singleShot(2500, updater.start)
    log_info(f"{APP_NAME} {VERSION} başlatıldı")
    code = app.exec()
    updater.stop()  # süren güncelleme denetimi (yeniden deneme beklemesi dahil) bitmeden QThread yok edilmesin
    lock.unlock()
    return code


if __name__ == "__main__":
    sys.exit(main())
