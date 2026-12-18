"""Resim sıkıştırma (Pillow + piexif)."""

from __future__ import annotations

import io
import math
import os
from pathlib import Path

from PIL import Image, ImageCms, ImageFile, ImageOps, features

from .atomic_output import CANCELLED, commit_temp, discard_temp, temp_path_for

try:
    import piexif
except ImportError:
    piexif = None

try:
    import pillow_heif
    pillow_heif.register_heif_opener()
except ImportError:
    pass

try:
    import pillow_avif  # noqa: F401
except ImportError:
    pass

try:
    import imagecodecs
    HAS_IMAGECODECS = True
except ImportError:
    HAS_IMAGECODECS = False


def _register_jxl_support() -> None:
    if not HAS_IMAGECODECS:
        return
    try:
        class JxlImageFile(ImageFile.ImageFile):
            format = "JXL"
            format_description = "JPEG XL image"

            def _open(self) -> None:
                data = self.fp.read()
                arr = imagecodecs.jpegxl_decode(data)
                img = Image.fromarray(arr)
                self._size = img.size
                self._mode = img.mode
                self._arr = arr

            def load(self):
                if hasattr(self, "_arr"):
                    img = Image.fromarray(self._arr)
                    self.im = img.im
                    del self._arr
                return ImageFile.ImageFile.load(self)

        Image.register_open(
            JxlImageFile.format,
            JxlImageFile,
            lambda prefix: prefix.startswith(b"\xff\n") or prefix.startswith(b"\x00\x00\x00\x0cJXL \r\n\x87\n"),
        )
        Image.register_extension(JxlImageFile.format, ".jxl")
        Image.register_mime(JxlImageFile.format, "image/jxl")
    except Exception:
        pass


_register_jxl_support()

# Bozuk/kesik görsel BAŞARILI sayılmasın: True iken eksik veri sessizce gri/yarım olarak
# kaydediliyor ve iş "ok" görünüyordu. False iken Pillow OSError verir ve dosya "hata" olur.
ImageFile.LOAD_TRUNCATED_IMAGES = False

IMAGE_EXTS = {".jpg", ".jpeg", ".png", ".webp", ".heic", ".heif", ".avif", ".jxl"}

# Çıktı biçimi seçimi ("original" = kaynağın biçimi; HEIC ve saydamsız PNG JPEG'e döner, bkz. compress).
FORMAT_ORIGINAL = "original"
FORMAT_EXTS = {"jpeg": ".jpg", "webp": ".webp", "avif": ".avif", "jxl": ".jxl"}
OUTPUT_FORMATS = (FORMAT_ORIGINAL, *FORMAT_EXTS)

# Üst veri politikası (video tarafıyla aynı adlar, bkz. video_compressor.metadata_args)
METADATA_KEEP, METADATA_STRIP_GPS, METADATA_STRIP_ALL = "keep", "strip_gps", "strip_all"

# Boyut hedefi araması: kalite bu tabana kadar düşer; sığmazsa resim küçültülür (taban biraz daha iner).
JXL_EFFORT = 7
TARGET_QUALITY_FLOOR = 55
TARGET_QUALITY_FLOOR_SCALED = 45
TARGET_MAX_ROUNDS = 6
TARGET_MIN_EDGE = 32


def normalize_format(value) -> str:
    text = str(value or "").strip().lower()
    if text in ("jpg", "jpeg"):
        return "jpeg"
    if text in ("jpegxl", "jpeg-xl", "jpeg xl"):
        return "jxl"
    return text if text in FORMAT_EXTS else FORMAT_ORIGINAL


def format_available(fmt: str) -> bool:
    """Bu kurulumda bu biçim yazılabilir mi? (JPEG XL imagecodecs, AVIF Pillow ya da pillow-avif ister.)"""
    fmt = normalize_format(fmt)
    if fmt == "jxl":
        return HAS_IMAGECODECS
    if fmt == "avif":
        return bool(features.check("avif")) or "AVIF" in Image.SAVE
    if fmt == "webp":
        return bool(features.check("webp"))
    return True


def image_output_path(dst: str, out_format=None) -> str:
    """Seçilen biçimin uzantısı (JPEG'e çevrilirken .jpeg kaynak .jpeg kalır); "original" -> değişmez."""
    fmt = normalize_format(out_format)
    if fmt == FORMAT_ORIGINAL:
        return dst
    ext = Path(dst).suffix.lower()
    if fmt == "jpeg" and ext in (".jpg", ".jpeg"):
        return dst
    return str(Path(dst).with_suffix(FORMAT_EXTS[fmt]))

# Pillow JPEG yazıcısı APP1 işaretçisinde en çok 65533 bayt EXIF kabul eder (aşarsa ValueError).
_MAX_EXIF_BYTES = 65000
_MAX_XMP_BYTES = 60000
# Kaynaktan gelip yazıcıların kendiliğinden kopyalayabildiği üst veri (Pillow'un AVIF yazıcısı exif/xmp'yi,
# JPEG yazıcısı yorumu img.info'dan alır): açıkça okunduktan sonra silinir, yalnızca seçime göre yazılır.
_INFO_METADATA = ("exif", "xmp", "XML:com.adobe.xmp", "comment", "Comment", "Description")
# "Konumu Sil" seçildi ama EXIF ayrıştırılamadığı için EXIF'in tamamı yazılmadı (bkz. compress(notes=...)).
NOTE_EXIF_DROPPED = "exif_dropped"

_RGB_MODES = frozenset({"RGB", "RGBA", "P", "PA"})
_GRAY_MODES = frozenset({"L", "LA"})


def _icc_for_mode(icc, mode: str):
    """ICC profili yalnızca renk uzayı kaydedilen görselin kipiyle uyuşuyorsa korunur.

    Örn. CMYK profili RGB'ye çevrilmiş görsele eklenirse renkler bozulur; bu durumda düşürülür.
    """
    if not icc or not isinstance(icc, (bytes, bytearray)) or len(icc) < 20:
        return None
    space = bytes(icc[16:20])
    if space == b"RGB " and mode in _RGB_MODES:
        return bytes(icc)
    if space == b"GRAY" and mode in _GRAY_MODES:
        return bytes(icc)
    if space == b"CMYK" and mode == "CMYK":
        return bytes(icc)
    return None


def _prepare_exif(exif, drop_gps: bool = False, drop_thumbnail: bool = False):
    """Kaynağın (HEIC dahil) ham EXIF baytlarını JPEG'e yazılabilir hale getirir.

    ``piexif.load(src)`` yalnızca JPEG/TIFF dosyalarını okur; HEIC'te hata verip EXIF'i kaybettiriyordu.
    Artık Pillow/pillow_heif'in açtığı ``img.info["exif"]`` baytları doğrudan kullanılır;
    Orientation 1'e çekilir (görsel zaten döndürüldü) ve çok büyükse küçük resim çıkarılır.
    ``drop_gps``: konum bilgisi (GPS IFD) silinir; EXIF ayrıştırılamazsa konumsuz olduğundan emin olunamaz, hiç
    yazılmaz.
    """
    if not exif or not isinstance(exif, (bytes, bytearray)):
        return None
    data = bytes(exif)
    if data[:4] in (b"II*\x00", b"MM\x00*"):
        # WebP/AVIF kaynakları EXIF'i başlıksız (yalın TIFF) verir; JPEG APP1 "Exif\0\0" ister (WebP/AVIF yazıcıları
        # başlığı kendileri ayıklar).
        data = b"Exif\x00\x00" + data
    if piexif is None:
        return None if drop_gps else (data if len(data) <= _MAX_EXIF_BYTES else None)
    try:
        parsed = piexif.load(data)
        changed = False
        if parsed.get("0th", {}).get(piexif.ImageIFD.Orientation, 1) != 1:
            parsed["0th"][piexif.ImageIFD.Orientation] = 1
            changed = True
        if drop_gps and (parsed.get("GPS") or piexif.ImageIFD.GPSTag in parsed.get("0th", {})):
            parsed["GPS"] = {}
            parsed.get("0th", {}).pop(piexif.ImageIFD.GPSTag, None)
            changed = True
        if (len(data) > _MAX_EXIF_BYTES or drop_thumbnail) and (parsed.get("thumbnail") or parsed.get("1st")):
            parsed["thumbnail"] = None
            parsed["1st"] = {}
            changed = True
        if changed:
            data = piexif.dump(parsed)
    except Exception:
        if drop_gps:
            return None
        # ayrıştırılamadı: ham baytlar boyut denetiminden geçerse aynen korunur
    return data if len(data) <= _MAX_EXIF_BYTES else None


def _source_xmp(info) -> bytes | None:
    """Kaynağın XMP paketi (JPEG/WebP/AVIF ``xmp`` baytları ya da PNG metni); yoksa ya da çok büyükse None."""
    raw = info.get("xmp") or info.get("XML:com.adobe.xmp")
    if isinstance(raw, str):
        raw = raw.encode("utf-8")
    if not isinstance(raw, (bytes, bytearray)) or not raw or len(raw) > _MAX_XMP_BYTES:
        return None
    return bytes(raw)


def _is_srgb(icc: bytes) -> bool:
    try:
        desc = ImageCms.getProfileDescription(ImageCms.ImageCmsProfile(io.BytesIO(icc)))
    except Exception:  # noqa: BLE001
        return False
    return "srgb" in str(desc).lower().replace(" ", "")


def _to_srgb(img, icc):
    """JPEG XL yazıcısı renk profili taşımaz: kaynak sRGB değilse (Display P3, Adobe RGB...) pikseller sRGB'ye
    çevrilir, yoksa renkler soluk/yanlış görünürdü. Çevrilemezse görsel olduğu gibi kalır."""
    if not icc or img.mode not in ("RGB", "RGBA") or bytes(icc[16:20]) != b"RGB " or _is_srgb(icc):
        return img
    try:
        src = ImageCms.ImageCmsProfile(io.BytesIO(icc))
        dst = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB"))
        return ImageCms.profileToProfile(img, src, dst, outputMode=img.mode)
    except Exception:  # noqa: BLE001
        return img


def _save_atomic(img, target: str, fmt: str, **opts) -> None:
    """Görseli önce geçici dosyaya yaz, başarıda asıl ada taşı; hatada geçiciyi sil."""
    tmp = temp_path_for(target)
    try:
        img.save(tmp, fmt, **opts)
        commit_temp(tmp, target)
    except BaseException:
        discard_temp(tmp)
        raise


def _write_bytes_atomic(target: str, data: bytes) -> None:
    tmp = temp_path_for(target)
    try:
        with open(tmp, "wb") as handle:
            handle.write(data)
        commit_temp(tmp, target)
    except BaseException:
        discard_temp(tmp)
        raise


class ImageCompressor:
    QUALITY = {
        "huge": {"size": 5000, "quality": 78},
        "large": {"size": 2000, "quality": 84},
        "mid": {"size": 1000, "quality": 88},
        "small": {"size": 0, "quality": 90},
    }

    @staticmethod
    def has_transparency(img) -> bool:
        if img.mode == "RGBA":
            extrema = img.getextrema()
            if extrema[3][0] < 255:
                return True
        if img.mode == "P" and "transparency" in img.info:
            return True
        if img.mode == "LA":
            return True
        return False

    @classmethod
    def optimal_quality(cls, size_kb: float) -> int:
        a = cls.QUALITY
        if size_kb > a["huge"]["size"]:
            return a["huge"]["quality"]
        if size_kb > a["large"]["size"]:
            return a["large"]["quality"]
        if size_kb > a["mid"]["size"]:
            return a["mid"]["quality"]
        return a["small"]["quality"]

    @classmethod
    def compress(
        cls,
        src: str,
        dst: str,
        max_width=None,
        max_height=None,
        fixed_quality=None,
        cancel_event=None,
        out_format=None,
        metadata=None,
        target_bytes=None,
        notes=None,
    ):
        """Görseli sıkıştırır. ``cancel_event`` ayarlıysa ağır adımlar arasında kontrol edilir
        ve ``(False, CANCELLED)`` döner (geçici dosya bırakılmaz).

        ``out_format``: "jpeg" | "webp" | "avif" | "jxl"; None/"original" = kaynağın biçimi (HEIC ve saydamsız PNG
        JPEG'e döner). ``metadata``: "keep" (varsayılan: EXIF + renk profili), "strip_gps" (konum silinir),
        "strip_all" (EXIF hiç yazılmaz; renk profili kalır, yoksa renkler kayardı). ``target_bytes``: çıktı en fazla
        bu kadar olur; önce kalite, gerekirse boyut düşürülür. Dönüş: (True, gerçek çıktı yolu) ya da (False, ileti).
        ``notes``: verilirse kullanıcıya söylenecek durumlar eklenir (``NOTE_EXIF_DROPPED``).
        """

        def cancelled() -> bool:
            return cancel_event is not None and cancel_event.is_set()

        if cancelled():
            return False, CANCELLED
        try:
            size_kb = os.path.getsize(src) / 1024
            ext = Path(src).suffix.lower()
            fmt_choice = normalize_format(out_format)
            dst = image_output_path(dst, fmt_choice)
            with Image.open(src) as img:
                img = ImageOps.exif_transpose(img)
                if cancelled():
                    return False, CANCELLED
                # exif_transpose Orientation'ı info["exif"]'ten çıkarır; metaveriyi bundan sonra al.
                src_icc = img.info.get("icc_profile")
                src_exif = img.info.get("exif")
                src_xmp = _source_xmp(img.info)
                src_comment = img.info.get("comment")
                for key in _INFO_METADATA:  # yazıcılar bunları kendiliğinden kopyalamasın (AVIF, JPEG yorumu)
                    img.info.pop(key, None)
                if max_width and max_height:
                    if img.width > max_width or img.height > max_height:
                        ratio = min(max_width / img.width, max_height / img.height, 1.0)
                        if ratio < 1.0:
                            img = img.resize(
                                (int(round(img.width * ratio)), int(round(img.height * ratio))),
                                Image.Resampling.LANCZOS,
                            )
                if cancelled():
                    return False, CANCELLED
                quality = int(fixed_quality if fixed_quality is not None else cls.optimal_quality(size_kb))
                fmt, dst = cls._choose_format(img, ext, dst, fmt_choice)
                if fmt in ("jxl", "avif", "webp") and not format_available(fmt):
                    raise OSError(f"{fmt.upper()} yazılamıyor: gerekli kitaplık bu kurulumda yok")
                img = cls._convert_for(img, fmt)
                for key in _INFO_METADATA:  # dönüştürme info'yu kopyalar
                    img.info.pop(key, None)
                if fmt == "jxl" and src_icc:
                    img = _to_srgb(img, src_icc)
                    src_icc = None  # JPEG XL çıktısına profil yazılmıyor; pikseller artık sRGB
                meta = {"exif": None, "xmp": None, "comment": None}
                if metadata != METADATA_STRIP_ALL:
                    meta["exif"] = _prepare_exif(src_exif, drop_gps=metadata == METADATA_STRIP_GPS,
                                                 drop_thumbnail=bool(target_bytes))
                    if metadata == METADATA_STRIP_GPS and src_exif and meta["exif"] is None and notes is not None:
                        notes.append(NOTE_EXIF_DROPPED)  # konumsuz yazılamadı: EXIF'in tamamı düşürüldü
                    if fmt == "png" or (fmt in ("webp", "avif") and metadata is None):
                        meta["exif"] = None  # eski davranış: EXIF yalnızca JPEG'de (açık "keep" seçiminde WebP/AVIF de)
                if metadata == METADATA_KEEP:
                    # XMP konum taşıyabilir ve güvenle ayıklanamaz: yalnızca "Koru"da yazılır; JPEG yorumu da.
                    meta["xmp"] = src_xmp if fmt in ("jpeg", "webp", "avif") else None
                    meta["comment"] = src_comment if fmt == "jpeg" else None
                elif metadata is None and fmt == "jpeg":
                    meta["comment"] = src_comment  # eski davranış (Pillow yorumu kopyalıyordu)
                progressive = ext == ".png" or size_kb > 1024

                def encode(image, q, fast=False):
                    return cls._encode(image, fmt, q, src_icc, meta, progressive, fast)

                data = encode(img, quality)
                if target_bytes and len(data) > int(target_bytes):
                    data = cls._fit_bytes(img, encode, quality, int(target_bytes), cancelled, fmt)
                    if data is CANCELLED:
                        return False, CANCELLED
                    if data is None:
                        return False, (
                            f"Hata: {os.path.basename(src)} — {TARGET_IMAGE_TOO_SMALL}:{int(target_bytes)}"
                        )
                if cancelled():
                    return False, CANCELLED
                _write_bytes_atomic(dst, data)
                return True, dst
        except Exception as exc:
            return False, f"Hata: {os.path.basename(src)} — {exc}"

    # ------------------------------------------------------------------ yardımcılar
    @classmethod
    def _choose_format(cls, img, ext: str, dst: str, fmt_choice: str) -> tuple[str, str]:
        """(yazılacak biçim, çıktı yolu). Seçim yoksa kaynağın biçimi: HEIC -> JPEG, PNG saydamsa PNG (palet),
        değilse JPEG; tanınmayan biçimler JPEG."""
        if fmt_choice != FORMAT_ORIGINAL:
            return fmt_choice, dst
        dst_ext = Path(dst).suffix.lower()
        if dst_ext == ".jxl":
            return "jxl", dst
        if dst_ext == ".avif":
            return "avif", dst
        if dst_ext == ".webp":
            return "webp", dst
        if dst_ext in (".jpg", ".jpeg"):
            return "jpeg", dst
        if ext == ".png" and dst_ext == ".png" and cls.has_transparency(img):
            return "png", dst
        return "jpeg", str(Path(dst).with_suffix(".jpg"))

    @classmethod
    def _convert_for(cls, img, fmt: str):
        """Biçimin yazabildiği renk kipine çevirir; saydamlık destekleyen biçimlerde korunur, JPEG'de beyaza oturur."""
        transparent = img.mode in ("RGBA", "LA", "P", "PA") and cls.has_transparency(img)
        if fmt == "png":
            # quantize LA (gri + saydamlık) kabul etmez ("image has wrong mode"): RGBA'ya çevrilir.
            return img if img.mode in ("RGBA", "P") else img.convert("RGBA")
        if fmt in ("webp", "avif"):
            if transparent:
                return img.convert("RGBA") if img.mode != "RGBA" else img
            return img if img.mode == "RGB" else img.convert("RGB")
        if fmt == "jxl":
            if transparent:
                return img.convert("RGBA") if img.mode != "RGBA" else img
            return img if img.mode in ("RGB", "L") else img.convert("RGB")
        # JPEG: saydam alanlar siyah değil beyaz olsun (logo/ekran görüntüsü çevirmede siyah zemin çıkıyordu)
        if transparent:
            rgba = img.convert("RGBA")
            canvas = Image.new("RGB", rgba.size, (255, 255, 255))
            canvas.paste(rgba, mask=rgba.getchannel("A"))
            return canvas
        if img.mode in ("RGB", "L", "CMYK"):
            return img
        return img.convert("RGB")

    @staticmethod
    def _encode(img, fmt: str, quality: int, src_icc, meta, progressive: bool, fast: bool = False) -> bytes:
        """Görseli belleğe yazar. ``meta``: {"exif", "xmp", "comment"} (None = yazılmaz; ya da yalnızca EXIF baytları).
        ``fast``: boyut aramasında daha hızlı ayar (WebP method 4). JPEG XL her zaman aynı ayarla kodlanır: hızlı
        ayarla bulunan kalite asıl ayarda farklı boyut veriyordu."""
        if not isinstance(meta, dict):
            meta = {"exif": meta}
        exif_bytes, xmp, comment = meta.get("exif"), meta.get("xmp"), meta.get("comment")
        icc = _icc_for_mode(src_icc, img.mode)
        if fmt == "jxl":
            if not HAS_IMAGECODECS:
                raise OSError("JPEG XL yazılamıyor: imagecodecs yok")
            import numpy as np

            return bytes(imagecodecs.jpegxl_encode(np.asarray(img), level=int(quality), effort=JXL_EFFORT))
        buf = io.BytesIO()
        if fmt == "png":
            palette = img.quantize(colors=256, method=2)
            opts = {"optimize": True}
            if icc:
                opts["icc_profile"] = icc
            palette.save(buf, "PNG", **opts)
            return buf.getvalue()
        if fmt == "avif":
            opts = {"quality": int(quality)}
        elif fmt == "webp":
            opts = {"quality": int(quality), "method": 4 if fast else 6}
        else:
            opts = {"quality": int(quality), "optimize": True, "progressive": bool(progressive)}
        # Boş değer açıkça verilir: Pillow'un AVIF yazıcısı verilmeyen exif/xmp'yi img.info'dan alıyordu.
        opts["exif"] = exif_bytes or b""
        opts["xmp"] = xmp or b""
        if fmt == "jpeg":
            opts["comment"] = comment or b""
        if icc:
            opts["icc_profile"] = icc
        img.save(buf, {"avif": "AVIF", "webp": "WEBP"}.get(fmt, "JPEG"), **opts)
        return buf.getvalue()

    @staticmethod
    def _fit_bytes(img, encode, quality: int, target: int, cancelled, fmt: str):
        """``target`` bayta sığan en iyi sonuç: önce en yüksek kalite (ikili arama), taban kalitede de sığmıyorsa
        resim küçültülüp yeniden aranır. Sığmazsa None, iptalde CANCELLED."""
        scale = 1.0
        floor = TARGET_QUALITY_FLOOR
        top = quality - 1  # ``quality`` zaten denendi ve sığmadı
        work = img
        for _ in range(TARGET_MAX_ROUNDS):
            if cancelled():
                return CANCELLED
            if fmt == "png":  # kalite ayarı yok: yalnızca küçültülür
                data = encode(work, quality)
                if len(data) <= target:
                    return data
                floor_size = len(data)
            else:
                lo = min(floor, max(1, top))
                data = encode(work, lo, fast=True)
                if len(data) <= target:
                    best, best_q = data, lo
                    lo, hi = lo + 1, top
                    while lo <= hi:
                        if cancelled():
                            return CANCELLED
                        mid = (lo + hi) // 2
                        trial = encode(work, mid, fast=True)
                        if len(trial) <= target:
                            best, best_q, lo = trial, mid, mid + 1
                        else:
                            hi = mid - 1
                    final = encode(work, best_q)  # asıl (yavaş, genelde daha küçük) ayarla son kez
                    return final if len(final) <= target else best
                floor_size = len(data)
            # Taban kalitede de büyük: piksel sayısı boyutla kabaca orantılı, kenarlar karekök oranında küçülür.
            ratio = min(0.9, math.sqrt(target / max(1, floor_size)) * 0.95)
            scale *= ratio
            size = (max(1, int(img.width * scale)), max(1, int(img.height * scale)))
            if min(size) < TARGET_MIN_EDGE:
                return None
            work = img.resize(size, Image.Resampling.LANCZOS)
            floor, top = TARGET_QUALITY_FLOOR_SCALED, quality
        return None


# Resim boyut hedefine en küçük hâlinde de sığmadı (ileti "…— önek:hedef"; iş kuyruğu arayüz dilinde açıklar).
TARGET_IMAGE_TOO_SMALL = "target_image_too_small"
