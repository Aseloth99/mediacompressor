"""Boyut hedefi ("Boyut Sınırı"): her çıktı dosyası en fazla N MB olsun. Qt'ye bağlı değil.

Pencere (``gui/main_window.py``), komut satırı (``src/cli.py``) ve iş kuyruğu aynı tabloyu ve hesabı kullanır.

* Hazır hedefler sitelerin kendi sınırları (Aralık 2026): Discord ücretsiz hesapta dosya başına 10 MB; e-posta 20 MB
  (Outlook'un sınırı; Gmail 25 MB'a kadar kabul eder, 20 MB ikisine de sığar); WhatsApp medya olarak gönderilen videoda
  64 MB (faq.whatsapp.com). 1 MB = 1 000 000 bayt alınır: sitelerin "MB"ı 1 048 576 bayt olsa bile çıktı yine sığar.
* Video: hedefe göre bit hızı hesaplanır (kap ek yükü ve hız denetimi payı düşülür); bit hızı düşükse çözünürlük
  ve 60 fps kaynakta kare hızı da azaltılır (küçük bit hızında 1080p, 720p'den kötü görünür). Kısa videolarda bit hızı
  çözünürlüğe göre bir tavanla sınırlanır: 10 saniyelik bir klip 20 MB'ı doldurmak için şişirilmez.
* Resim: önce normal ayarla yazılır; sığmazsa kalite, o da yetmezse boyut düşürülür (``image_compressor``).
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass
from typing import Optional

MB = 1_000_000
KB = 1_000

OFF = "off"
# Ayar kimliği -> MB. Sıra = menüdeki sıra (küçükten büyüğe).
TARGET_PRESETS: dict[str, float] = {"discord": 10, "email": 20, "whatsapp": 64}

# Özel değer sınırları (MB): 50 KB'lık başvuru fotoğrafından 4 GB'lık arşive kadar.
CUSTOM_MIN_MB = 0.05
CUSTOM_MAX_MB = 4000.0

# Video hesabı
SAFETY = 0.96               # hız denetiminin sapması ve kap için pay: hedefin %96'sı hedeflenir
RETRY_MARGIN = 0.95         # hedef aşılırsa yeni bit hızı ölçülen sapmanın bu kadar altına iner
MAX_ATTEMPTS = 3            # ilk kodlama + en çok iki düzeltme
MIN_VIDEO_KBPS = 64         # bunun altında görüntü seçilemez hâle gelir: "hedef çok küçük"
MIN_AUDIO_KBPS = 48
# Aynı görüntü kalitesi için gereken bit hızı oranı (H.264 = 1): HEVC ~%30, AV1 ~%40 daha az bit ister.
CODEC_EFFICIENCY = {"h264": 1.0, "hevc": 1.4, "av1": 1.6}
# H.264 eşdeğeri bit hızı (kbps, 30 fps) -> en uzun kenar sınırı. Değerler yaygın akış merdivenlerine yakındır
# (YouTube/Twitch önerileri): 1080p ~4,5 Mbps, 720p ~2,5 Mbps, 480p ~1,2 Mbps...
RESOLUTION_LADDER: tuple[tuple[float, Optional[int]], ...] = (
    (4500, None), (2500, 1920), (1200, 1280), (600, 854), (300, 640), (0, 426),
)
# 60 fps kaynak bu bit hızının (H.264 eşdeğeri) altında 30 fps'ye indirilir: kare başına iki kat bit kalır.
HALVE_FPS_BELOW_KBPS = 6000
# Bit hızı tavanı: piksel x kare başına bit. Bunun üstü gözle ayırt edilmez; hedef ne kadar büyük olursa olsun aşılmaz.
BPP_CEILING = {"h264": 0.12, "hevc": 0.085, "av1": 0.07}


# --------------------------------------------------------------------------------------------- ayar değerleri
def normalize_setting(value) -> str:
    """config.json'daki değer -> "off" | hazır kimlik | "7.5mb" (geçersizse "off")."""
    text = str(value or "").strip().lower()
    if text in TARGET_PRESETS:
        return text
    mb = custom_mb(text)
    return f"{mb:g}mb" if mb is not None else OFF


def custom_mb(value) -> Optional[float]:
    """Özel değer ("7.5mb", "7,5", "500kb") -> MB; geçersiz ya da sınır dışıysa None."""
    text = str(value or "").strip().lower().replace(",", ".").replace(" ", "")
    match = re.fullmatch(r"(\d+(?:\.\d+)?)(mb|kb|m|k)?", text)
    if not match:
        return None
    number = float(match.group(1))
    if match.group(2) in ("kb", "k"):
        number /= 1000.0
    if not CUSTOM_MIN_MB <= number <= CUSTOM_MAX_MB:
        return None
    return round(number, 3)


def target_bytes(setting) -> Optional[int]:
    """Ayar değeri -> bayt; kapalıysa None."""
    key = normalize_setting(setting)
    if key == OFF:
        return None
    mb = TARGET_PRESETS.get(key)
    if mb is None:
        mb = custom_mb(key)
    return int(mb * MB) if mb else None


def format_target(nbytes: int) -> str:
    """Hedefin kısa yazımı: 10 000 000 -> "10 MB", 500 000 -> "500 KB", 7 500 000 -> "7.5 MB"."""
    if nbytes < MB:
        return f"{nbytes / KB:g} KB"
    return f"{round(nbytes / MB, 2):g} MB"


# --------------------------------------------------------------------------------------------- video planı
@dataclass
class VideoPlan:
    video_kbps: int
    audio_kbps: int                 # akış başına; ses yoksa 0
    max_width: Optional[int]        # uygulanacak genişlik sınırı (kullanıcınınkiyle birleşik); None = yok
    fps: Optional[float]            # uygulanacak kare hızı; None = kaynağınki
    capped: bool = False            # bit hızı tavana çekildi (hedef dolmayacak, gerek yok)


def _audio_kbps(per_stream_kbps: float, wanted: int) -> int:
    """Ses bit hızı: hedef darsa ses de küçülür (ama konuşma anlaşılır kalır)."""
    if per_stream_kbps >= 1500:
        return wanted
    if per_stream_kbps >= 800:
        return min(wanted, 128)
    if per_stream_kbps >= 400:
        return min(wanted, 96)
    if per_stream_kbps >= 200:
        return min(wanted, 64)
    return min(wanted, MIN_AUDIO_KBPS)  # kullanıcı daha düşüğünü seçtiyse o


def parse_kbps(text) -> int:
    """"128k" -> 128 (anlaşılmazsa 128)."""
    digits = "".join(c for c in str(text or "") if c.isdigit())
    return int(digits) if digits else 128


def display_size(width, height, rotation) -> Optional[tuple[int, int]]:
    """Görüntülenen boyut: 90/270 derece döndürülmüş (dikey çekim) videoda genişlik ile yükseklik yer değiştirir."""
    try:
        w, h = int(width or 0), int(height or 0)
    except (TypeError, ValueError):
        return None
    if w <= 0 or h <= 0:
        return None
    try:
        quarter = int(round(float(rotation or 0) / 90.0)) % 2 == 1
    except (TypeError, ValueError):
        quarter = False
    return (h, w) if quarter else (w, h)


def _width_for_long_edge(long_edge: int, size: Optional[tuple[int, int]]) -> int:
    """En uzun kenar sınırı -> genişlik sınırı (programın ölçek süzgeci genişliği sınırlar)."""
    if size is None:
        return long_edge
    w, h = size
    if w >= h:
        return long_edge
    return max(2, int(long_edge * w / h) // 2 * 2)


def _out_size(size: Optional[tuple[int, int]], max_width: Optional[int]) -> Optional[tuple[int, int]]:
    if size is None:
        return None
    w, h = size
    if max_width and w > max_width:
        return max_width, max(2, int(h * max_width / w))
    return w, h


def container_overhead(seconds: float, fps: Optional[float], audio_streams: int) -> int:
    """MP4 kabının kendi payı (bayt): sabit başlık + kare/ses paketi başına tablo girdileri."""
    frames = min(float(fps or 30.0), 120.0)
    return int(24_000 + seconds * (frames + 47.0 * audio_streams) * 14)


def plan_video(
    target: int,
    duration: float,
    *,
    codec: str,
    audio_streams: int,
    audio_kbps: int,
    width=None,
    height=None,
    rotation=0,
    src_fps: Optional[float] = None,
    max_width: Optional[int] = None,
    fps: Optional[float] = None,
) -> Optional[VideoPlan]:
    """Hedef bayta sığacak kodlama planı; hedef bu süre için çok küçükse None (bkz. ``minimum_bytes``).

    ``max_width``/``fps``: kullanıcının kendi sınırları (planınki bunlardan büyük olamaz). ``audio_streams``: çıktıdaki
    ses akışı sayısı (ses kaldırıldıysa 0)."""
    seconds = max(0.1, float(duration or 0.0))
    source_rate = float(src_fps) if src_fps else None
    out_fps = fps
    rate = min(float(x) for x in (out_fps, source_rate, 60.0) if x) if (out_fps or source_rate) else 30.0
    budget_bits = max(0, int(target) - container_overhead(seconds, rate, audio_streams)) * 8 * SAFETY
    total_kbps = budget_bits / seconds / 1000.0
    a_kbps = _audio_kbps(total_kbps / audio_streams, int(audio_kbps)) if audio_streams else 0
    video_kbps = total_kbps - a_kbps * audio_streams
    if video_kbps < MIN_VIDEO_KBPS:
        return None
    efficiency = CODEC_EFFICIENCY.get(codec, 1.0)
    equivalent = video_kbps * efficiency
    # Yüksek kare hızı yarıya iner (60 -> 30, 59,94 -> 29,97, 50 -> 25, 120 -> 30): yalnızca 31'in üstündeyse
    current = min(x for x in (out_fps, source_rate) if x) if (out_fps or source_rate) else None
    if current and current > 31 and equivalent < HALVE_FPS_BELOW_KBPS:
        while current > 31:
            current /= 2.0
        current = round(current, 3)
        out_fps = current
    per_30 = equivalent / max(1.0, (current or 30.0) / 30.0)
    long_edge = next(edge for limit, edge in RESOLUTION_LADDER if per_30 >= limit)
    size = display_size(width, height, rotation)
    plan_width = max_width
    if long_edge is not None:
        ladder_width = _width_for_long_edge(long_edge, size)
        if size is None or ladder_width < size[0]:
            plan_width = min(plan_width, ladder_width) if plan_width else ladder_width
    capped = False
    out = _out_size(size, plan_width)
    if out is not None:
        ceiling = out[0] * out[1] * (current or 30.0) * BPP_CEILING.get(codec, 0.12) / 1000.0
        if video_kbps > ceiling:
            video_kbps, capped = max(float(MIN_VIDEO_KBPS), ceiling), True
    return VideoPlan(int(video_kbps), a_kbps, plan_width, out_fps, capped)


def minimum_bytes(duration: float, audio_streams: int, fps: Optional[float] = None,
                  audio_kbps: Optional[int] = None) -> int:
    """Bu süredeki videonun sığabileceği en küçük hedef (bayt): en düşük görüntü + ses bit hızı."""
    seconds = max(0.1, float(duration or 0.0))
    audio_floor = min(MIN_AUDIO_KBPS, int(audio_kbps)) if audio_kbps else MIN_AUDIO_KBPS
    kbps = MIN_VIDEO_KBPS + audio_floor * audio_streams
    bits = kbps * 1000.0 * seconds
    return int(math.ceil(bits / 8 / SAFETY + container_overhead(seconds, min(float(fps or 30.0), 60.0), audio_streams)))


def next_video_kbps(kbps: int, actual: int, target: int) -> int:
    """Hedef aşıldı: ölçülen sapmaya göre yeni (daha düşük) bit hızı."""
    if actual <= 0:
        return int(kbps * RETRY_MARGIN)
    return int(kbps * (target / actual) * RETRY_MARGIN)
