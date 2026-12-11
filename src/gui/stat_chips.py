"""Alttaki durum satırları için baloncuklar (chip): "25.3 GB → 1.9 GB", "tasarruf 23.5 GB (-%92.6)", "süre 11 dk".

`StatChips` eski tek satırlık etiketin yerini alır; `setText("a  ·  b  ·  c")` metni parçalara böler, her parça
bir baloncuk olur. `text()` aynı metni döndürür (kayıt satırı ve testler metni kullanır). Boşken yer kaplamaz.
Dar pencerede baloncuklar alt satıra geçer (akış yerleşimi), hiçbiri kırpılmaz.

Görünüm `QLabel#stat_chip` ve `kind` özelliğiyle tema stil sayfasından gelir (bkz. theme_manager):
  ""      nötr     (boyut, süre, geçen/kalan)
  "good"  vurgu    (kazanılan yer)
  "ok"    yeşil    (başarılı sayısı)
  "fail"  kırmızı  (hatalı sayısı)
  "muted" soluk    (atlanan sayısı)
"""

from __future__ import annotations

from typing import Callable, Iterable

from PyQt6.QtCore import QPoint, QRect, QSize, Qt
from PyQt6.QtWidgets import QLabel, QLayout, QLayoutItem, QSizePolicy, QWidget

SEP = "  ·  "


class FlowLayout(QLayout):
    """Soldan sağa dizer, sığmayanı alt satıra geçirir; yüksekliği genişliğe göre (heightForWidth)."""

    def __init__(self, parent: QWidget | None = None, hspacing: int = 6, vspacing: int = 6):
        super().__init__(parent)
        self._items: list[QLayoutItem] = []
        self._h = hspacing
        self._v = vspacing
        self.setContentsMargins(0, 0, 0, 0)

    def addItem(self, item: QLayoutItem) -> None:  # noqa: N802 (Qt adı)
        self._items.append(item)

    def count(self) -> int:
        return len(self._items)

    def itemAt(self, index: int):  # noqa: N802
        return self._items[index] if 0 <= index < len(self._items) else None

    def takeAt(self, index: int):  # noqa: N802
        return self._items.pop(index) if 0 <= index < len(self._items) else None

    def expandingDirections(self) -> Qt.Orientation:  # noqa: N802
        return Qt.Orientation(0)

    def hasHeightForWidth(self) -> bool:  # noqa: N802
        return True

    def heightForWidth(self, width: int) -> int:  # noqa: N802
        return self._arrange(QRect(0, 0, width, 0), apply=False)

    def setGeometry(self, rect: QRect) -> None:  # noqa: N802
        super().setGeometry(rect)
        self._arrange(rect, apply=True)

    def sizeHint(self) -> QSize:  # noqa: N802
        """Hepsi tek satırda: istenen genişlik budur; daha darsa heightForWidth satırları çoğaltır."""
        shown = [i.sizeHint() for i in self._items if not i.isEmpty()]
        m = self.contentsMargins()
        if not shown:
            return QSize(0, 0)
        width = sum(s.width() for s in shown) + self._h * (len(shown) - 1)
        return QSize(width + m.left() + m.right(), max(s.height() for s in shown) + m.top() + m.bottom())

    def minimumSize(self) -> QSize:  # noqa: N802
        size = QSize()
        for item in self._items:
            if not item.isEmpty():
                size = size.expandedTo(item.minimumSize())
        m = self.contentsMargins()
        return size + QSize(m.left() + m.right(), m.top() + m.bottom())

    def _arrange(self, rect: QRect, apply: bool) -> int:
        m = self.contentsMargins()
        area = rect.adjusted(m.left(), m.top(), -m.right(), -m.bottom())
        x, y, line_h = area.x(), area.y(), 0
        for item in self._items:
            if item.isEmpty():
                continue
            hint = item.sizeHint()
            if x > area.x() and x + hint.width() > area.right() + 1:
                x = area.x()
                y += line_h + self._v
                line_h = 0
            if apply:
                item.setGeometry(QRect(QPoint(x, y), hint))
            x += hint.width() + self._h
            line_h = max(line_h, hint.height())
        return y + line_h - rect.y() + m.bottom()


class StatChips(QWidget):
    """Baloncuk satırı. `classify(parça) -> kind` setText ile gelen parçaların görünümünü seçer."""

    def __init__(self, classify: Callable[[str], str] | None = None, parent: QWidget | None = None, wrap: bool = True):
        super().__init__(parent)
        self.setObjectName("stat_chips")
        self._classify = classify or (lambda _part: "")
        self._text = ""
        self._chips: list[QLabel] = []
        if wrap:
            self._lay: QLayout = FlowLayout(self)
            sp = QSizePolicy(QSizePolicy.Policy.Preferred, QSizePolicy.Policy.Preferred)
            sp.setHeightForWidth(True)
            self.setSizePolicy(sp)
        else:
            from PyQt6.QtWidgets import QHBoxLayout

            self._lay = QHBoxLayout(self)
            self._lay.setContentsMargins(0, 0, 0, 0)
            self._lay.setSpacing(6)
            self.setSizePolicy(QSizePolicy.Policy.Maximum, QSizePolicy.Policy.Fixed)
        self.setVisible(False)

    # Eski QLabel ile aynı arayüz ------------------------------------------------------------------------------
    def text(self) -> str:
        return self._text

    def setText(self, text: str) -> None:  # noqa: N802
        text = text or ""
        parts = [p.strip() for p in text.split(SEP) if p.strip()] if text else []
        self.set_chips(((p, self._classify(p)) for p in parts), text=text)

    # Baloncuklar -----------------------------------------------------------------------------------------------
    def chips(self) -> list[tuple[str, str]]:
        return [(c.text(), c.property("kind") or "") for c in self._chips if not c.isHidden()]

    def set_chips(self, chips: Iterable[tuple[str, str]], text: str | None = None) -> None:
        chips = [(str(t), k or "") for t, k in chips if str(t).strip()]
        while len(self._chips) < len(chips):
            label = QLabel(self)
            label.setObjectName("stat_chip")
            label.setTextFormat(Qt.TextFormat.PlainText)
            label.setAlignment(Qt.AlignmentFlag.AlignCenter)
            label.setSizePolicy(QSizePolicy.Policy.Fixed, QSizePolicy.Policy.Fixed)
            self._lay.addWidget(label)
            self._chips.append(label)
        for i, label in enumerate(self._chips):
            if i < len(chips):
                value, kind = chips[i]
                if label.text() != value:
                    label.setText(value)
                if (label.property("kind") or "") != kind:
                    label.setProperty("kind", kind)
                    label.style().unpolish(label)
                    label.style().polish(label)
                label.setVisible(True)
            else:
                label.setVisible(False)
        self._text = text if text is not None else SEP.join(v for v, _ in chips)
        self.setVisible(bool(chips))
        self._lay.invalidate()
        self.updateGeometry()
