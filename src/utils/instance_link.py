"""Tek kopya bağlantısı (Qt yerel soketi): ikinci başlatma çalışan kopyayı öne getirir ve Gönder menüsünden gelen
yolları ona iletir; çalışan kopya iletiyi alınca onaylar.

* İleti NUL baytıyla biter (``instance_message.encode`` + ``END``); sunucu tam iletiyi alınca ``ACK`` yazar.
  İkinci başlatma yalnızca onayı görünce "teslim edildi" der; yoksa (çalışan kopya donmuş) yollar kaybolmasın diye
  çağıran hata koduyla çıkar.
* Sunucu bağlantı başına en çok ``MAX_MESSAGE`` bayt ve ``RECEIVE_TIMEOUT_MS`` süre bekler; aşan bağlantı kapatılır.
  Eski sürümlerin sonlandırıcısız ``raise`` iletisi bağlantı kapanınca okunur.
* Kanal adı kullanıcıya özeldir ve yalnızca o kullanıcı bağlanabilir (aynı bilgisayardaki başka bir oturum, başka
  kullanıcının penceresine dosya gönderemez).
"""

from __future__ import annotations

import hashlib
import os
import sys
import time
from typing import Callable, Iterable

from . import instance_message

END = b"\0"
ACK = b"ok\n"
MAX_MESSAGE = 4 * 1024 * 1024
RECEIVE_TIMEOUT_MS = 10_000
CONNECT_WAIT_S = 5.0     # kilit tutuluyor ama sunucu henüz dinlemiyor olabilir (aynı anda iki açılış)
ACK_WAIT_MS = 8_000


def user_socket_name(base: str) -> str:
    """Kullanıcıya özel kanal adı (Windows adlandırılmış kanalları tüm oturumlarda ortaktır)."""
    if sys.platform == "win32":
        who = f"{os.environ.get('USERDOMAIN', '')}\\{os.environ.get('USERNAME', '')}".lower()
    else:
        getter = getattr(os, "getuid", None)
        who = str(getter()) if getter else os.environ.get("USER", "")
    return f"{base}-{hashlib.sha256(who.encode('utf-8')).hexdigest()[:12]}"


def send(name: str, paths: Iterable[str] = (), *, connect_wait: float = CONNECT_WAIT_S,
         ack_wait_ms: int = ACK_WAIT_MS) -> bool:
    """Çalışan kopyaya iletir. Yol varsa onay beklenir: True yalnızca teslim edildiyse. Yalnızca öne getirmede
    bağlanmak yeter."""
    from PyQt6.QtNetwork import QLocalSocket

    items = list(paths)
    deadline = time.monotonic() + max(0.0, connect_wait)
    sock = QLocalSocket()
    while True:
        sock.connectToServer(name)
        if sock.waitForConnected(250):
            break
        sock.abort()
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.25)
    try:
        sock.write(instance_message.encode(items) + END)
        if not sock.waitForBytesWritten(2000):
            return False
        if not items:
            sock.waitForReadyRead(1000)  # onay beklenmez ama kısa süre verilir (öne getirme hemen işlenir)
            return True
        received = b""
        end_at = time.monotonic() + ack_wait_ms / 1000.0
        while ACK not in received:
            left = int((end_at - time.monotonic()) * 1000)
            if left <= 0 or not sock.waitForReadyRead(left):
                return False
            received += bytes(sock.readAll())
        return True
    finally:
        sock.disconnectFromServer()
        if sock.state() != QLocalSocket.LocalSocketState.UnconnectedState:
            sock.waitForDisconnected(1000)


def listen(name: str):
    """Kullanıcıya özel (yalnızca bu kullanıcının bağlanabildiği) sunucu; dinleyemezse None."""
    from PyQt6.QtNetwork import QLocalServer

    QLocalServer.removeServer(name)
    server = QLocalServer()
    server.setSocketOptions(QLocalServer.SocketOption.UserAccessOption)
    server.listen(name)  # dinleyemese de program açılır (önceki davranış; ikinci kopyalar yalnızca öne getiremez)
    return server


def serve(server, on_raise: Callable[[], None], on_paths: Callable[[list], None]) -> None:
    """Sunucuya bağlanan her ikinci başlatmayı işler: öne getirme hemen, yollar ileti tamamlanınca (onaylanarak)."""
    from PyQt6.QtCore import QTimer

    def accept() -> None:
        while server.hasPendingConnections():
            conn = server.nextPendingConnection()
            if conn is None:
                return
            _Connection(conn, on_paths, QTimer)
            on_raise()

    server.newConnection.connect(accept)


class _Connection:
    """Bir bağlantının alımı: boyut sınırı, süre sınırı, tamamlanınca onay ve yolların teslimi."""

    _alive: set = set()  # Qt nesneleri kapanana dek Python tarafı silinmesin

    def __init__(self, conn, on_paths, timer_cls) -> None:
        self.conn = conn
        self.on_paths = on_paths
        self.buf = bytearray()
        self.done = False
        self.timer = timer_cls(conn)
        self.timer.setSingleShot(True)
        self.timer.timeout.connect(self._timeout)
        self.timer.start(RECEIVE_TIMEOUT_MS)
        conn.readyRead.connect(self._read)
        conn.disconnected.connect(self._closed)
        _Connection._alive.add(self)

    def _read(self) -> None:
        if self.done:
            self.conn.readAll()
            return
        self.buf.extend(bytes(self.conn.readAll()))
        end = self.buf.find(END)
        if (end if end >= 0 else len(self.buf)) > MAX_MESSAGE:
            self.done = True  # sınırı aşan ileti: okunmaz, onaylanmaz
            self.timer.stop()
            self.conn.abort()
            return
        if end >= 0:
            self._finish(bytes(self.buf[:end]))
            self.conn.write(ACK)
            self.conn.flush()

    def _finish(self, message: bytes) -> None:
        self.done = True
        self.timer.stop()
        paths = instance_message.decode(message)
        if paths:
            self.on_paths(paths)

    def _timeout(self) -> None:
        if not self.done:
            self.done = True
            self.conn.abort()

    def _closed(self) -> None:
        if not self.done and self.buf and len(self.buf) <= MAX_MESSAGE:
            self._finish(bytes(self.buf))  # eski sürümün sonlandırıcısız iletisi
        self.done = True
        self.timer.stop()
        self.conn.deleteLater()
        _Connection._alive.discard(self)
