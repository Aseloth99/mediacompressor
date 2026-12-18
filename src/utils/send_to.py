"""Dosya Gezgini'nin Gönder (Send To) menüsü: seçili dosya ve klasörleri tek tıkla kuyruğa ekleyen kısayol.

Kısayol kullanıcının Gönder klasörüne (``%APPDATA%\\Microsoft\\Windows\\SendTo``) yazılır; yönetici izni ya da kayıt
defteri gerekmez. Gezgin seçili öğelerin yollarını programa komut satırı argümanı olarak verir; program zaten açıksa
yollar çalışan kopyaya iletilir (bkz. ``instance_message`` ve ``main.py``).

* Paketlenmiş exe: kısayol exe'nin kendisine. Kaynaktan çalışırken: ``pythonw.exe "main.py"``.
* Exe taşınır ya da Katılımsız kurulumla yeri değişirse açılışta kısayol yeni yere çevrilir (``refresh``).
* Testler gerçek Gönder klasörüne dokunmasın diye ``MC_SENDTO_DIR`` ortam değişkeni klasörü değiştirir.
"""

from __future__ import annotations

import ctypes
import os
import sys
from pathlib import Path
from typing import Optional

from . import tektik

FOLDERID_SEND_TO = "8983036C-27C0-404B-8F08-102D10DCFD74"
ENV_OVERRIDE = "MC_SENDTO_DIR"
# Kısayolun olası adları (arayüz dili değişince eskisi de bulunsun): Türkçe ve İngilizce uygulama adı.
LINK_NAMES = ("Medya Sıkıştırıcı", "Media Compressor", "MediaCompressor")


def supported() -> bool:
    return sys.platform == "win32"


def sendto_dir() -> Path:
    override = os.environ.get(ENV_OVERRIDE)
    if override:
        return Path(override)
    try:
        return tektik.known_folder(FOLDERID_SEND_TO)
    except Exception:  # noqa: BLE001 - eski sistem / API yok: bilinen yer
        return Path(os.environ.get("APPDATA", "")) / "Microsoft" / "Windows" / "SendTo"


def launch_command() -> tuple[Path, str]:
    """(hedef program, argümanlar): exe'de exe'nin kendisi; kaynaktan pencere açmayan pythonw + main.py."""
    if getattr(sys, "frozen", False):
        return Path(sys.executable), ""
    exe = Path(sys.executable)
    pythonw = exe.with_name("pythonw.exe")
    main_py = Path(__file__).resolve().parents[2] / "main.py"
    return (pythonw if pythonw.is_file() else exe), f'"{main_py}"'


def _links() -> list[Path]:
    folder = sendto_dir()
    return [folder / f"{name}.lnk" for name in LINK_NAMES]


def installed() -> Optional[Path]:
    """Var olan kısayolumuz (yoksa None)."""
    return next((lnk for lnk in _links() if lnk.is_file()), None)


def _make_link(lnk: Path, target: Path, args: str, app_id: str, description: str) -> None:
    """Gönder kısayolu (tektik'in kısayol yapıcısının argüman alan hâli; aynı COM arayüzleri)."""
    W, I, V = ctypes.c_wchar_p, ctypes.c_int, ctypes.c_void_p
    with tektik._Com():
        link, store, persist = V(), V(), V()
        try:
            ctypes.oledll.ole32.CoCreateInstance(
                ctypes.byref(tektik._GUID.of(tektik._CLSID_SHELL_LINK)), None, 1,
                ctypes.byref(tektik._GUID.of(tektik._IID_SHELL_LINK_W)), ctypes.byref(link))
            tektik._vcall(link, 20, ctypes.HRESULT, (W,), str(target))  # SetPath
            if args:
                tektik._vcall(link, 11, ctypes.HRESULT, (W,), args)  # SetArguments
            tektik._vcall(link, 9, ctypes.HRESULT, (W,), str(target.parent))  # SetWorkingDirectory
            if description:
                tektik._vcall(link, 7, ctypes.HRESULT, (W,), description)  # SetDescription
            tektik._vcall(link, 17, ctypes.HRESULT, (W, I), str(target), 0)  # SetIconLocation
            if app_id:
                tektik._vcall(link, 0, ctypes.HRESULT, (V, V), ctypes.byref(tektik._GUID.of(tektik._IID_PROPERTY_STORE)),
                              ctypes.byref(store))
                key = tektik._PROPERTYKEY(tektik._GUID.of(tektik._PKEY_APP_ID[0]), tektik._PKEY_APP_ID[1])
                tektik._vcall(store, 6, ctypes.HRESULT, (V, V), ctypes.byref(key),
                              ctypes.byref(tektik._PROPVARIANT(31, 0, 0, 0, app_id)))  # SetValue(VT_LPWSTR)
                tektik._vcall(store, 7, ctypes.HRESULT, ())  # Commit
            tektik._vcall(link, 0, ctypes.HRESULT, (V, V), ctypes.byref(tektik._GUID.of(tektik._IID_PERSIST_FILE)),
                          ctypes.byref(persist))
            lnk.parent.mkdir(parents=True, exist_ok=True)
            tektik._vcall(persist, 6, ctypes.HRESULT, (W, I), str(lnk), 1)  # Save
        finally:
            for obj in (persist, store, link):
                tektik._release(obj)


def install(name: str, app_id: str, description: str = "") -> Path:
    """Kısayolu ``name`` adıyla oluşturur (eski adlı kısayolumuz varsa kaldırılır); yolunu döndürür."""
    if not supported():
        raise OSError("Gönder menüsü yalnızca Windows'ta var")
    remove()
    target, args = launch_command()
    lnk = sendto_dir() / f"{name}.lnk"
    _make_link(lnk, target, args, app_id, description)
    if not lnk.is_file():
        raise OSError(f"kısayol yazılamadı: {lnk}")
    return lnk


def remove() -> None:
    """Kısayolumuzu (hangi dilde adlandırıldıysa) siler; yoksa bir şey yapmaz."""
    for lnk in _links():
        try:
            lnk.unlink()
        except FileNotFoundError:
            pass


def refresh(name: str, app_id: str, description: str = "") -> bool:
    """Kısayol varsa ve başka bir exe'yi gösteriyorsa (program taşındı) ya da adı arayüz dilinden farklıysa (dil
    değişti) yeniden oluşturulur. Değişti mi?"""
    if not supported():
        return False
    lnk = installed()
    if lnk is None:
        return False
    target, _args = launch_command()
    try:
        current = tektik.shortcut_target(lnk)
    except Exception:  # noqa: BLE001
        current = ""
    same_target = bool(current) and os.path.normcase(os.path.abspath(current)) == os.path.normcase(str(target))
    if same_target and lnk.name == f"{name}.lnk":
        return False
    install(name, app_id, description)
    return True
