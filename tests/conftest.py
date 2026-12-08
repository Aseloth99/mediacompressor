"""pytest ortak kurulumu: her test dosyasindan ONCE `_support` yuklenir.

`_support` uc seyi surec genelinde kurar: yalitilmis kullanici profili (APPDATA / LOCALAPPDATA gecici dizine),
offscreen Qt + gercek yazi tipi klasoru (QT_QPA_FONTDIR) ve GERCEK kayit defterine yazma kilidi. Tek dosya calistirilirken
de (`pytest tests/test_x.py`) gecerli olsun diye burada; `unittest discover` ile calistirirken `_support`'u ilk ice aktaran
test dosyasi ayni kurulumu yapar.
"""

from __future__ import annotations

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import _support  # noqa: E402

import pytest  # noqa: E402


@pytest.fixture(autouse=True)
def _no_real_registry_writes():
    """Uygulama kodu kayit defteri hatasini yutsa bile (ornegin `startup._win_add` False doner), gercek kayit defterine
    yazmaya CALISAN test basarisiz sayilir."""
    before = len(_support.REGISTRY_WRITE_ATTEMPTS)
    yield
    attempts = _support.REGISTRY_WRITE_ATTEMPTS[before:]
    if attempts:
        pytest.fail(f"test gercek kayit defterine yazmaya calisti: {attempts}")
