"""İkinci başlatmanın çalışan kopyaya gönderdiği ileti (tek kopya soketi üzerinden). Qt'ye bağlı değil.

* ``b"raise"``: pencereyi öne getir (eski sürümlerin de gönderdiği ileti).
* ``b"add\\n" + yollar``: Gönder menüsünden ya da komut satırından gelen dosya/klasörler kuyruğa eklensin. Yollar
  UTF-8, satır başına bir yol (Windows yolunda satır sonu olamaz). Eski bir kopya bu iletiyi de "öne gel" sayar.
"""

from __future__ import annotations

import os
from typing import Iterable

RAISE = b"raise"
ADD_PREFIX = b"add\n"


def external_paths(argv: Iterable[str]) -> list[str]:
    """Komut satırındaki dosya/klasör yolları (Gezgin'in "Gönder"i mutlak yol verir). Bayraklar (``--minimized``) ve
    bayrak değerleri (``--wait-pid 123``) mutlak, var olan yol olmadığından ayıklanır."""
    found: list[str] = []
    for arg in list(argv)[1:]:
        text = str(arg or "").strip().strip('"')
        if not text or text.startswith("-") or not os.path.isabs(text):
            continue
        if os.path.exists(text) and text not in found:
            found.append(text)
    return found


def encode(paths: Iterable[str]) -> bytes:
    items = [str(p) for p in paths if p and "\n" not in str(p)]
    if not items:
        return RAISE
    return ADD_PREFIX + "\n".join(items).encode("utf-8")


def decode(data: bytes) -> list[str]:
    """İletideki yollar (öne getirme iletisinde ya da bozuk iletide boş liste)."""
    raw = bytes(data or b"")
    if not raw.startswith(ADD_PREFIX):
        return []
    try:
        text = raw[len(ADD_PREFIX):].decode("utf-8")
    except UnicodeDecodeError:
        return []
    return [line for line in text.split("\n") if line.strip()]
