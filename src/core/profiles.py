"""Sıkıştırma profilleri ve çözünürlük tabloları: Qt'ye bağlı değil.

Pencere (``gui/main_window.py``) ve komut satırı (``src/cli.py``) aynı tabloyu kullanır; profil değerleri tek yerde
durur.
"""

from __future__ import annotations

from .app_info import BITRATE_AUTO

DEFAULT_PROFILE = "balanced"
DEFAULT_PRESET = "slow"  # gelişmiş ayarlardaki "İşleme hızı" varsayılanı (config.json "preset")

# Görünen ad -> en büyük genişlik (px); "Orijinal" = küçültme yok. Pencere özel değerleri ("1284px") çalışırken ekler.
VIDEO_RES = {"720p": 1280, "1080p": 1920, "1440p": 2560, "Orijinal": None}
IMAGE_RES = {"1920px": 1920, "2400px": 2400, "3840px": 3840, "Orijinal": None}

PROFILES = {
    "balanced": {
        "label": "Dengeli",
        "codec": "h264",
        "bitrate": BITRATE_AUTO,
        "video_res": "1080p",
        "image_res": "2400px",
        "image_quality": 80,
        "crf": 24,
        "audio": "128k",
    },
    "fast": {
        "label": "Hızlı Paylaşım",
        "codec": "h264",
        "bitrate": BITRATE_AUTO,
        "video_res": "1080p",
        "image_res": "1920px",
        "image_quality": 80,
        "crf": 26,
        "audio": "128k",
    },
    "quality": {
        "label": "Yüksek Kalite",
        "codec": "h264",
        "bitrate": BITRATE_AUTO,
        "video_res": "Orijinal",
        "image_res": "3840px",
        "image_quality": 90,
        "crf": 20,
        "audio": "192k",
    },
    "custom": {"label": "Özel"},
}


def parse_image_res(text: str) -> int | None:
    """Resim sınırı metni ("2400px", "Orijinal", özel "1600px") -> px; "Orijinal" ya da rakamsız -> None."""
    if text == "Orijinal":
        return None
    if text in IMAGE_RES:
        return IMAGE_RES[text]
    digits = "".join(c for c in str(text) if c.isdigit())
    return int(digits) if digits else None


def parse_video_res(text: str) -> int | None:
    """Video sınırı metni ("1080p", "Orijinal", özel "1284px") -> en büyük genişlik (px)."""
    if text == "Orijinal":
        return None
    if text in VIDEO_RES:
        return VIDEO_RES[text]
    digits = "".join(c for c in str(text) if c.isdigit())
    return int(digits) if digits else None
