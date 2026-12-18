"""Testler arasi ortak yardimcilar (unittest discover -s tests ile ayni dizinden import edilir)."""

from __future__ import annotations

import atexit
import os
import pathlib
import sys
import tempfile
import unittest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
if os.name == "nt":
    # Offscreen platformun Windows'ta yazi tipi veritabani yok: her harf 12 px'lik kutu olarak olculur/cizilir ve
    # metin genisligi / sigma testleri yanilir. Gercek glifler icin sistem yazi tipi klasoru gosterilir.
    os.environ.setdefault("QT_QPA_FONTDIR", os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts"))

# Uygulama gunlugu/ayar/veri dizinleri gercek kullanici profiline degil gecici dizine yazsin
# (logger ve helpers ortam degiskenlerini cagri aninda okur; bu modul src'den once import edilir).
_SANDBOX = tempfile.mkdtemp(prefix="mc_profile_")
for _name in ("APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME"):
    os.environ[_name] = _SANDBOX
# Gezgin'in Gönder klasörü (bilinen klasör API'si APPDATA'yı izlemez): testler gerçek kısayollara dokunmasın.
os.environ["MC_SENDTO_DIR"] = os.path.join(_SANDBOX, "SendTo")
if os.name != "nt":
    # macOS (~/Library/...) ve Linux (~/.config yedegi) yollari HOME'dan turetilir: gercek profile yazma.
    os.environ["HOME"] = _SANDBOX


def _cleanup_sandbox() -> None:
    import logging
    import shutil

    logging.shutdown()
    shutil.rmtree(_SANDBOX, ignore_errors=True)


atexit.register(_cleanup_sandbox)


# --------------------------------------------------------------------------- gercek kayit defteri korumasi

REGISTRY_WRITE_ATTEMPTS: list = []


def _install_registry_guard() -> None:
    """Hicbir test GERCEK kayit defterine (HKCU Run dahil) yazamaz: yazma girisimi AssertionError verir ve
    `REGISTRY_WRITE_ATTEMPTS` listesine yazilir (uygulama kodu istisnayi yutsa bile iz kalir; pytest'te `conftest.py`
    boyle bir testi basarisiz sayar).

    Kullanicinin gercek "Acilista Baslat" kaydi bir kardes uygulamanin testi tarafindan sessizce degistirilmisti;
    bu koruma bunu kokten engeller. Sahte `winreg` modulu enjekte eden testler (test_legacy_migration) etkilenmez:
    yalnizca gercek modulun yazma islevleri kilitlenir, okuma (tema, MachineGuid) calismaya devam eder.
    """
    try:
        import winreg
    except ImportError:  # Windows disi
        return
    if getattr(winreg, "_mc_test_guard", False):
        return
    # yalnizca YAZMA bitleri (KEY_READ'in paylastigi READ_CONTROL 0x20000 biti sayilmaz): SET_VALUE, CREATE_SUB_KEY,
    # CREATE_LINK, DELETE
    write_mask = 0x0002 | 0x0004 | 0x0020 | 0x10000

    def refuse(name):
        def blocked(*args, **kwargs):
            REGISTRY_WRITE_ATTEMPTS.append((name, args[:2]))
            raise AssertionError(f"testler gercek kayit defterine yazamaz: winreg.{name}{args[:2]}")
        return blocked

    for name in ("SetValueEx", "SetValue", "DeleteValue", "DeleteKey", "DeleteKeyEx", "CreateKey", "CreateKeyEx",
                 "SaveKey", "LoadKey", "FlushKey"):
        if hasattr(winreg, name):
            setattr(winreg, name, refuse(name))

    real_open = winreg.OpenKey

    def guarded_open(key, sub_key, reserved=0, access=winreg.KEY_READ):
        if access & write_mask:
            REGISTRY_WRITE_ATTEMPTS.append(("OpenKey(write)", (sub_key, access)))
            raise AssertionError(f"testler gercek kayit defterini yazma erisimiyle acamaz: {sub_key!r}")
        return real_open(key, sub_key, reserved, access)

    winreg.OpenKey = guarded_open
    winreg.OpenKeyEx = guarded_open
    winreg._mc_test_guard = True


_install_registry_guard()

ROOT = pathlib.Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))


# "Otomatik bitrate" sentineli (ayri bir adimda src.core.app_info.BITRATE_AUTO olacak).
AUTO_BITRATE = "auto"


class TempDirTestCase(unittest.TestCase):
    """Her test icin gecici dizin; gercek kullanici dizinlerine dokunulmaz."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="mc_test_")
        self.addCleanup(self._tmp.cleanup)
        self.tmp = pathlib.Path(self._tmp.name)

    def listing(self, folder: pathlib.Path | str) -> list[str]:
        """Klasordeki (alt klasorler dahil) dosyalarin goreli yollari, sirali."""
        folder = pathlib.Path(folder)
        return sorted(
            str(p.relative_to(folder)).replace("\\", "/")
            for p in folder.rglob("*") if p.is_file()
        )


def make_image(path, size=(64, 48), fmt="JPEG", mode="RGB", noise=True, **save_kwargs):
    """Test icin kucuk bir gorsel yazar ve yolunu dondurur."""
    from PIL import Image

    path = str(path)
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    channels = len(mode)
    data = os.urandom(size[0] * size[1] * channels) if noise else bytes(size[0] * size[1] * channels)
    img = Image.frombytes(mode, size, data)
    img.save(path, fmt, **save_kwargs)
    return path


class SignalLog:
    """JobWorker sinyallerini toplar (ayni thread'de dogrudan baglanti)."""

    def __init__(self, worker) -> None:
        self.logs: list[str] = []
        self.done: list[tuple[str, str, object]] = []
        self.started: list[str] = []
        self.finished: list[dict] = []
        worker.log.connect(self.logs.append)
        worker.file_started.connect(self.started.append)
        worker.file_done.connect(lambda p, s, e: self.done.append((p, s, e)))
        worker.finished_job.connect(self.finished.append)

    def statuses(self) -> list[str]:
        return [s for _, s, _ in self.done]
