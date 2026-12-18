"""MediaCompressor komut satırı (betikler ve yapay zekâ ajanları için): ``MediaCompressor.exe --cli <komut> [...]``.

Komutlar: ``compress`` (dosya/klasör sıkıştırır), ``probe`` (medya bilgisi), ``profiles`` (profillerin birebir
ayarları), ``encoders`` (bu PC'deki donanım kodlayıcıları), ``help`` ve ``version``. Çıktı biçimi, çıkış kodları ve
stdout'un konsolsuz exe'de nasıl yazıldığı ``utils/cli_io.py``'de.

``main.py`` bu modülü Katılımsız kurulumdan, güncelleme denemesinden, tek kopya kilidinden ve QApplication'dan ÖNCE
çağırır: pencere, tepsi simgesi, bildirim, güncelleme denetimi ya da Açılışta Başlat kaydı yoktur ve pencereli program
açıkken de çalışır. Qt pencere modülleri (QtWidgets/QtGui) hiç yüklenmez; yalnızca ``compress``, sinyalleri için
QtCore kullanan ``JobWorker``'ı (pencerenin kullandığı iş kuyruğunun kendisi) çalıştırır, QApplication oluşturulmaz.
Sıkıştırma mantığı kopyalanmaz: ``collect_files`` + ``JobWorker`` + ``VideoCompressor``/``ImageCompressor`` aynen
kullanılır; ayarlar pencerenin ``_collect_settings`` sözlüğüyle aynı biçimdedir. Ayar dosyasına (config.json)
dokunulmaz.
"""

from __future__ import annotations

import os
import re
import threading
import time
from pathlib import Path
from typing import Any, Optional

from .core.app_info import APP_ID, BITRATE_AUTO, EXE_NAME, VERSION
from .core.profiles import DEFAULT_PRESET, DEFAULT_PROFILE, PROFILES, parse_image_res, parse_video_res
from .utils.cli_io import Command, CliError, CliUsageError, Option, run

PROGRAM = EXE_NAME
PROFILE_NAMES = ("balanced", "fast", "quality")
CODECS = ("h264", "hevc", "av1")
GPU_CHOICES = ("auto", "cpu", "nvenc", "amf", "qsv", "vaapi", "videotoolbox")
VIDEO_RES_NAMES = {"720p": "720p", "1080p": "1080p", "1440p": "1440p", "original": "Orijinal"}
IMAGE_RES_NAMES = {"1920": "1920px", "2400": "2400px", "3840": "3840px", "original": "Orijinal"}
IMAGE_FORMATS = ("original", "jpeg", "webp", "avif", "jxl")
METADATA_CHOICES = {"keep": "keep", "strip-location": "strip_gps", "strip-all": "strip_all"}
PROGRESS_INTERVAL = 0.5  # aynı videonun yüzde satırları en sık bu aralıkla (sn)

DESCRIPTION = (
    "MediaCompressor shrinks photos and videos (FFmpeg for video, optional GPU encoding). This command line runs "
    "the same compression engine as the window, without opening a window."
)
NOTES = [
    "Relative paths are resolved against the current folder.",
    "compress never overwrites: a file whose output already exists is skipped (status skipped, reason output_exists).",
    "Two inputs never share one output name: when they would (a.png and a.jpg both becoming a.jpg, or two x.jpg "
    "from different folders), the second is saved as 'a (png).jpg' or 'x (2).jpg'; files[].output shows the name.",
    "Videos need FFmpeg (found on PATH or in the app's own FFmpeg folder); images do not.",
    "Options given on the command line override the chosen profile; settings saved in the window are not used.",
    "From cmd.exe use 'start /wait' (or pipe the output) so the shell waits for the result and the exit code.",
    "To stop a running command, end the process you started (or press Ctrl+C in a terminal): the current file is "
    "abandoned, its half-written output is removed and the result line reports error.code cancelled (exit code 1).",
]


# --------------------------------------------------------------------------------------------- değer çevirileri
def _int_in(text: str, low: int, high: int) -> int:
    try:
        value = int(str(text).strip())
    except ValueError:
        raise ValueError(f"expected a whole number from {low} to {high}, got {text!r}") from None
    if not low <= value <= high:
        raise ValueError(f"expected a whole number from {low} to {high}, got {value}")
    return value


def _crf(text: str) -> int:
    return _int_in(text, 0, 51)


def _image_quality(text: str) -> Optional[int]:
    if str(text).strip().lower() == "auto":
        return None
    return _int_in(text, 1, 100)


# Özel boyut sınırları pencerenin "Özel..." kutularıyla aynı (main_window: video 240-7680, görsel 100-10000)
VIDEO_PX_RANGE = (240, 7680)
IMAGE_PX_RANGE = (100, 10000)


def _custom_px(text: str, low: int, high: int) -> int:
    raw = str(text).strip().lower()
    digits = raw[:-2] if raw.endswith("px") else raw
    if not digits.isdigit() or not low <= int(digits) <= high:
        raise ValueError(f"expected a named size or a size in pixels from {low} to {high}, got {text!r}")
    return int(digits)


def _video_res(text: str) -> tuple[str, Optional[int]]:
    """(-> etiket, en büyük genişlik px | None). Adlar ya da özel genişlik ("1600", "1600px").

    Özel genişlik pencerede olduğu gibi çifte yuvarlanır (4:2:0'da genişlik çift olmalı; 1285 -> 1284) ve sonuçtaki
    ``settings`` gerçekten kullanılan değeri gösterir."""
    key = str(text).strip().lower()
    if key in ("orijinal", "none"):
        key = "original"
    if key in VIDEO_RES_NAMES:
        return key, parse_video_res(VIDEO_RES_NAMES[key])
    try:
        px = _custom_px(key, *VIDEO_PX_RANGE)
    except ValueError:
        low, high = VIDEO_PX_RANGE
        raise ValueError(
            f"use one of {', '.join(VIDEO_RES_NAMES)} or a width in pixels from {low} to {high}, got {text!r}"
        ) from None
    px -= px % 2
    return str(px), px


def _image_res(text: str) -> tuple[str, Optional[int]]:
    key = str(text).strip().lower()
    if key in ("orijinal", "none"):
        key = "original"
    key = key[:-2] if key.endswith("px") and key[:-2] in IMAGE_RES_NAMES else key
    if key in IMAGE_RES_NAMES:
        return key, parse_image_res(IMAGE_RES_NAMES[key])
    try:
        px = _custom_px(key, *IMAGE_PX_RANGE)
    except ValueError:
        low, high = IMAGE_PX_RANGE
        raise ValueError(
            f"use one of {', '.join(IMAGE_RES_NAMES)} or a size in pixels from {low} to {high}, got {text!r}"
        ) from None
    return str(px), px


def _target_size(text: str) -> tuple[str, Optional[int]]:
    """(-> ayar değeri, bayt | None). discord / email / whatsapp / off ya da "25MB", "8.5mb", "500KB", "12"."""
    from .core import target_size

    key = str(text).strip().lower().replace(" ", "")
    if key in ("off", "none", "0"):
        return target_size.OFF, None
    if key in target_size.TARGET_PRESETS:
        return key, target_size.target_bytes(key)
    if target_size.custom_mb(key) is None:
        raise ValueError(
            "use discord (10 MB), email (20 MB), whatsapp (64 MB), off, or a size such as 25MB, 8.5MB or 500KB "
            f"(a bare number is MB; {target_size.CUSTOM_MIN_MB:g} to {target_size.CUSTOM_MAX_MB:g} MB), got {text!r}"
        )
    setting = target_size.normalize_setting(key)
    return setting, target_size.target_bytes(setting)


def _video_label(name: str) -> str:
    """Profil tablosundaki ad ("1080p", "Orijinal") -> komut satırı adı ("1080p", "original")."""
    return "original" if name == "Orijinal" else name


def _image_label(name: str) -> str:
    return "original" if name == "Orijinal" else name.removesuffix("px")


def _secs(value: Optional[float]) -> Optional[int]:
    return None if value is None else int(round(max(0.0, value)))


def _ffmpeg_missing(extra: Optional[dict] = None) -> CliError:
    return CliError(
        "ffmpeg_missing",
        "FFmpeg was not found, and videos need it. Put ffmpeg on PATH, or open MediaCompressor once and click "
        "Download FFmpeg.",
        extra,
    )


def _find_ffmpeg():
    from .core.ffmpeg_manager import FFmpegManager

    manager = FFmpegManager()
    manager.find()
    return manager


# --------------------------------------------------------------------------------------------- compress
_METHOD_RE = re.compile(r"^([A-Za-z0-9]+) \(([A-Za-z0-9]+)\)$")


class _CompressTracker:
    """JobWorker sinyallerini ilerleme satırlarına ve dosya sonuçlarına çevirir.

    Sinyaller iş parçacığında doğrudan (DirectConnection) çağrılır; bir Qt yuvasındaki yakalanmamış Python hatası
    süreci düşürdüğü için her işleyici kendi hatasını yutar."""

    def __init__(self, ctx, files: list[str], kinds: dict[str, str], sizes: dict[str, int]):
        from .core.eta import EtaSmoother, JobEta

        self.ctx = ctx
        self.files = files
        self.kinds = kinds
        self.index = {path: i + 1 for i, path in enumerate(files)}
        self.total = len(files)
        self.records: dict[str, dict] = {}
        self.started_at: dict[str, float] = {}
        self.last_emit: dict[str, float] = {}
        self.eta = JobEta([(p, sizes.get(p, 1)) for p in files], time.time())
        self._smooth_cls = EtaSmoother
        self.overall_smooth = EtaSmoother()
        self.file_smooth: dict[str, Any] = {}
        self.finished_info: Optional[dict] = None
        self.handler_errors: list[str] = []
        self._lock = threading.Lock()

    def _overall(self, now: float) -> dict:
        fraction = self.eta.fraction()
        remaining = self.eta.remaining()
        smoothed = self.overall_smooth.update(remaining, now) if remaining is not None else None
        if fraction >= 1.0:
            smoothed = 0.0
        return {"overall_percent": round(fraction * 100, 1), "overall_eta_seconds": _secs(smoothed)}

    def _base(self, path: str) -> dict:
        return {"index": self.index.get(path), "total": self.total, "file": path, "kind": self.kinds.get(path)}

    def _guard(self, fn, *args) -> None:
        try:
            with self._lock:
                fn(*args)
        except Exception as exc:  # noqa: BLE001 - Qt yuvasından hata kaçmasın
            self.handler_errors.append(f"{type(exc).__name__}: {exc}")

    # sinyal işleyicileri
    def on_started(self, path: str) -> None:
        self._guard(self._started, path)

    def on_progress(self, path: str, ratio: float) -> None:
        self._guard(self._progress, path, ratio)

    def on_done(self, path: str, status: str, extra) -> None:
        self._guard(self._done, path, status, extra)

    def on_finished(self, info: dict) -> None:
        self.finished_info = dict(info or {})

    def _started(self, path: str) -> None:
        now = time.time()
        self.started_at[path] = now
        self.eta.started(path, now)
        self.file_smooth[path] = self._smooth_cls()
        self.ctx.progress(stage="file_start", **self._base(path), **self._overall(now))

    def _progress(self, path: str, ratio: float) -> None:
        from .core.eta import file_eta

        now = time.time()
        ratio = max(0.0, min(1.0, float(ratio)))
        self.eta.progress(path, ratio, now)
        last = self.last_emit.get(path)
        if last is not None and now - last < PROGRESS_INTERVAL:
            return
        self.last_emit[path] = now
        t0 = self.started_at.get(path, now)
        remain = file_eta(now - t0, ratio)
        smoother = self.file_smooth.get(path)
        if smoother is not None and remain is not None:
            remain = smoother.update(remain, now)
        self.ctx.progress(
            stage="file_progress", **self._base(path), percent=round(ratio * 100, 1), eta_seconds=_secs(remain),
            **self._overall(now),
        )

    def _done(self, path: str, status: str, extra) -> None:
        now = time.time()
        self.eta.finished(path, status, now)
        seconds = now - self.started_at.get(path, now)
        record = _file_record(path, self.kinds.get(path), status, extra, seconds)
        self.records[path] = record
        fields = {k: v for k, v in record.items() if k not in ("input", "kind")}
        self.ctx.progress(stage="file_done", **self._base(path), **fields, **self._overall(now))


def _file_record(path: str, kind: Optional[str], status: str, extra, seconds: float) -> dict:
    """JobWorker'ın file_done sinyali -> sonuçtaki dosya kaydı."""
    from .core.job_manager import KEPT_ORIGINAL_SUFFIX

    record: dict[str, Any] = {"input": path, "kind": kind}
    info = extra if isinstance(extra, dict) else {}
    if status == "ok":
        size_in, size_out = int(info.get("in") or 0), int(info.get("out") or 0)
        record.update(
            status="ok", output=info.get("path"), input_bytes=size_in, output_bytes=size_out,
            saved_bytes=size_in - size_out,
            ratio=round(size_out / size_in, 4) if size_in else None,
            saved_percent=round((size_in - size_out) / size_in * 100, 1) if size_in else None,
            seconds=round(seconds, 2),
        )
        if "msg" in info:
            method = str(info.get("msg") or "")
            kept = method.endswith(KEPT_ORIGINAL_SUFFIX)
            if kept:
                method = method[: -len(KEPT_ORIGINAL_SUFFIX)]
            record["method"] = method
            match = _METHOD_RE.match(method)
            if match:
                record["encoder"] = match.group(2).lower()
            record["kept_original"] = kept
        fit = info.get("fit")
        if isinstance(fit, dict):  # boyut sınırıyla kodlanan video: seçilen plan
            record["fit"] = {
                "target_bytes": fit.get("target_bytes"), "video_kbps": fit.get("video_kbps"),
                "audio_kbps": fit.get("audio_kbps") or None, "max_width": fit.get("max_width"),
                "fps": fit.get("fps"), "attempts": fit.get("attempts"), "two_pass": bool(fit.get("two_pass")),
            }
    elif status == "skip":
        reason = {"exists": "output_exists", "unsupported": "unsupported_type"}.get(info.get("reason"), "skipped")
        record.update(status="skipped", reason=reason)
        if info.get("path"):
            record["output"] = info["path"]
    elif status == "fail":
        record.update(status="failed", error=str(extra) if extra else "failed", seconds=round(seconds, 2))
    else:
        record.update(status="cancelled")
    return record


def _totals(records: list[dict], seconds: float) -> dict:
    ok = [r for r in records if r["status"] == "ok"]
    size_in = sum(r["input_bytes"] for r in ok)
    size_out = sum(r["output_bytes"] for r in ok)
    return {
        "files": len(records),
        "ok": len(ok),
        "skipped": sum(1 for r in records if r["status"] == "skipped"),
        "failed": sum(1 for r in records if r["status"] == "failed"),
        "cancelled": sum(1 for r in records if r["status"] == "cancelled"),
        "input_bytes": size_in,
        "output_bytes": size_out,
        "saved_bytes": size_in - size_out,
        "ratio": round(size_out / size_in, 4) if size_in else None,
        "saved_percent": round((size_in - size_out) / size_in * 100, 1) if size_in else None,
        "seconds": round(seconds, 2),
    }


def _wait_for_worker(worker, ctx) -> bool:
    """İş bitene kadar bekler; kesildiyse (Ctrl+C, başlatıcı sonlandırıldı) True.

    İlk kesmede iş durdurulur (ffmpeg sonlandırılır, yarım çıktı silinir) ve yine sonuna kadar beklenir: ikinci bir
    Ctrl+C beklemeyi yarıda bırakıp yarım ``.mcpart`` dosyası ya da dosya listesi olmayan bir sonuç bırakmaz. İş
    bitince kesmeler kapatılır (``ctx.finishing``): sonuç satırı her durumda yazılır."""
    interrupted = stop_sent = False
    while True:
        try:
            if interrupted and not stop_sent:
                worker.stop()
                stop_sent = True
            while worker.isRunning():
                worker.wait(250)
            ctx.finishing()
            return interrupted
        except KeyboardInterrupt:
            interrupted = True


def _default_output_dir() -> str:
    from .utils.helpers import default_output_dir
    from .utils.locales import get_system_language

    return default_output_dir(get_system_language())


def _compress(ctx) -> dict:
    from .core.image_compressor import IMAGE_EXTS
    from .core.video_compressor import VIDEO_EXTS
    from .utils.config import FILE_TYPE_ALL

    opts = ctx.opts
    sources = [os.path.abspath(os.path.expanduser(p)) for p in ctx.args]
    missing = [p for p in sources if not os.path.exists(p)]
    if missing:
        raise CliUsageError("path_not_found", f"Path not found: {missing[0]}", {"missing": missing})
    out_dir = os.path.abspath(os.path.expanduser(opts["out"])) if opts.get("out") else _default_output_dir()
    if os.path.exists(out_dir) and not os.path.isdir(out_dir):
        raise CliUsageError("invalid_value", f"--out must be a folder, but a file has that name: {out_dir}")
    source_dirs = [p if os.path.isdir(p) else os.path.dirname(p) for p in sources]
    clash = next((d for d in source_dirs if os.path.normcase(d) == os.path.normcase(out_dir)), None)
    if clash is not None:
        # Her çıktı kaynağın kendi adına düşer: hepsi "zaten var" diye atlanır ve iş boşuna "başarılı" görünürdü.
        raise CliUsageError(
            "output_is_input",
            f"--out must not be a source folder ({clash}): every output would land on its own source. "
            "Choose another folder.",
        )
    from .core.job_manager import SKIP_DIR_NAMES

    output_named = [p for p in sources if os.path.isdir(p) and os.path.basename(p).casefold() in SKIP_DIR_NAMES]

    profile_name = opts["profile"]
    spec = PROFILES[profile_name]
    codec = opts["codec"] or spec["codec"]
    crf = opts["crf"] if opts["crf"] is not None else int(spec["crf"])
    res_label, video_width = opts["res"] or (_video_label(spec["video_res"]), parse_video_res(spec["video_res"]))
    img_label, image_size = opts["image_res"] or (_image_label(spec["image_res"]), parse_image_res(spec["image_res"]))
    image_quality = opts["image_quality"]  # None = otomatik (dosya boyutuna göre), pencerenin varsayılanı
    gpu_choice = opts["gpu"] or "auto"
    subfolders = bool(opts["subfolders"])
    remove_audio = bool(opts["remove_audio"])
    target_setting, target_bytes = opts["target_size"] or ("off", None)
    image_format = opts["image_format"] or "original"
    metadata_name = opts["metadata"] or "keep"
    metadata = METADATA_CHOICES[metadata_name]
    from .core.image_compressor import format_available

    if image_format != "original" and not format_available(image_format):
        raise CliError("format_unavailable", f"--image-format {image_format} cannot be written by this build: a "
                       "required image library is missing.")

    media_exts = IMAGE_EXTS | VIDEO_EXTS
    unsupported = [
        p for p in sources if os.path.isfile(p) and Path(p).suffix.lower() not in media_exts
    ]
    from .core.job_manager import JobWorker, collect_files

    _common, files = collect_files(sources, out_dir, FILE_TYPE_ALL, subfolders, keep_order=True)
    kinds = {p: ("image" if Path(p).suffix.lower() in IMAGE_EXTS else "video") for p in files}
    sizes = {}
    for p in files:
        try:
            sizes[p] = max(1, os.path.getsize(p))
        except OSError:
            sizes[p] = 1
    unsupported_records = [
        {"input": p, "kind": None, "status": "skipped", "reason": "unsupported_type"} for p in unsupported
    ]
    settings_echo: dict[str, Any] = {
        "profile": profile_name, "codec": codec, "crf": crf, "bitrate": BITRATE_AUTO, "preset": DEFAULT_PRESET,
        "res": res_label, "video_max_width": video_width, "image_res": img_label, "image_max_size": image_size,
        "image_quality": "auto" if image_quality is None else image_quality, "audio_bitrate": spec["audio"],
        "remove_audio": remove_audio, "subfolders": subfolders, "gpu": gpu_choice,
        "target_size": target_setting, "target_bytes": target_bytes, "image_format": image_format,
        "metadata": metadata_name,
    }
    base = {"output_dir": out_dir, "settings": settings_echo}
    warnings: list[str] = []
    for folder in output_named:
        # Pencereyle aynı kural: çıktı klasörü adındaki klasörün doğrudan içi taranmaz (önceki sonuçlar yeniden
        # sıkıştırılmasın); bu klasör bilerek verildiyse sessiz "dosya yok" yanıltıcı olurdu.
        warnings.append(
            f"{folder}: files directly inside a folder named '{os.path.basename(folder)}' are not compressed, "
            "because that is the name of an output folder. Rename the folder, or pass the files themselves."
        )
    if not files:
        message = "No supported photo or video files were found in the given paths."
        if output_named:
            message += " " + warnings[0]
        extra = {**base, "files": unsupported_records, "totals": _totals(unsupported_records, 0.0)}
        if warnings:
            extra["warnings"] = warnings
        raise CliError("no_files", message, extra)

    videos = [p for p in files if kinds[p] == "video"]
    manager = None
    gpu_mode = "cpu"
    if videos:
        manager = _find_ffmpeg()
        if not manager.ffmpeg_path:
            raise _ffmpeg_missing({**base, "videos": len(videos)})
        if gpu_choice != "cpu":
            ctx.progress(stage="prepare", message="Detecting video encoders")
            from .core.gpu_detector import GpuDetector

            gpu_mode = GpuDetector(manager.ffmpeg_path).detect().resolve_mode(gpu_choice)
            if gpu_choice != "auto" and gpu_mode != gpu_choice:
                warnings.append(f"--gpu {gpu_choice} is not available on this PC; {gpu_mode} is used instead.")
        settings_echo["gpu_family"] = gpu_mode

    try:
        os.makedirs(out_dir, exist_ok=True)
    except OSError as exc:
        raise CliError("output_dir_failed", f"Could not create the output folder {out_dir}: {exc}", base) from None

    settings = {  # pencerenin _collect_settings sözlüğüyle aynı anahtarlar
        "sources": sources,
        "output_dir": out_dir,
        "file_type": FILE_TYPE_ALL,
        "scan_subfolders": subfolders,
        "ffmpeg_path": manager.ffmpeg_path if manager else None,
        "ffprobe_path": manager.ffprobe_path if manager else None,
        "gpu_mode": gpu_mode,
        "codec": codec,
        "bitrate": BITRATE_AUTO,
        "crf": crf,
        "preset": DEFAULT_PRESET,
        "audio_bitrate": spec["audio"],
        "video_res": video_width,
        "image_res": image_size,
        "image_quality": image_quality,
        "fps": None,
        "remove_audio": remove_audio,
        "target_bytes": target_bytes,
        "image_format": image_format,
        "metadata": metadata,
        "overrides": {},
        "keep_order": True,
        "lang": "en",  # hata ayrıntıları İngilizce
        "profile": profile_name,
    }
    ctx.progress(
        stage="start", total=len(files), total_bytes=sum(sizes.values()), images=len(files) - len(videos),
        videos=len(videos), output_dir=out_dir,
    )
    tracker = _CompressTracker(ctx, files, kinds, sizes)
    worker = JobWorker(settings)
    from PyQt6.QtCore import Qt

    direct = Qt.ConnectionType.DirectConnection
    worker.file_started.connect(tracker.on_started, direct)
    worker.file_progress.connect(tracker.on_progress, direct)
    worker.file_done.connect(tracker.on_done, direct)
    worker.finished_job.connect(tracker.on_finished, direct)
    started = time.time()
    worker.start()
    interrupted = _wait_for_worker(worker, ctx)
    elapsed = time.time() - started

    cancelled = interrupted or bool((tracker.finished_info or {}).get("cancelled"))

    def unreported(path: str) -> dict:
        # İptalde başlamamış dosyalar; iptal yoksa iş beklenmedik biçimde durmuştur (ayrıntı uygulama günlüğünde).
        if cancelled:
            return {"input": path, "kind": kinds[path], "status": "cancelled"}
        return {"input": path, "kind": kinds[path], "status": "failed",
                "error": "Not processed: the job stopped unexpectedly (see the MediaCompressor log)."}

    records = [tracker.records.get(p) or unreported(p) for p in files] + unsupported_records
    result = {**base, "files": records, "totals": _totals(records, elapsed)}
    if warnings:
        result["warnings"] = warnings
    if tracker.handler_errors:
        result["internal_warnings"] = tracker.handler_errors[:5]
    if cancelled:
        raise CliError("cancelled", "The job was cancelled before it finished.", result)
    failed = result["totals"]["failed"]
    if failed:
        raise CliError("files_failed", f"{failed} of {len(records)} file(s) failed; see files[].error.", result)
    return result


# --------------------------------------------------------------------------------------------- probe
def _probe_image(path: str) -> dict:
    from PIL import Image

    from .core import image_compressor  # noqa: F401 - HEIC/AVIF/JPEG XL açıcılarını kaydeder

    try:
        with Image.open(path) as img:
            info: dict[str, Any] = {
                "format": img.format, "width": int(img.width), "height": int(img.height), "mode": img.mode,
            }
            try:
                orientation = img.getexif().get(0x0112)
            except Exception:  # noqa: BLE001
                orientation = None
            if orientation:
                info["exif_orientation"] = int(orientation)
            frames = int(getattr(img, "n_frames", 1) or 1)
            if frames > 1:
                info["frames"] = frames
    except Exception as exc:  # noqa: BLE001 - bozuk ya da tanınmayan görsel
        raise CliError("probe_failed", f"Could not read the image: {exc}") from None
    return info


def _probe(ctx) -> dict:
    from .core.image_compressor import IMAGE_EXTS
    from .core.video_compressor import VIDEO_EXTS, VideoCompressor, first_video

    path = os.path.abspath(os.path.expanduser(ctx.args[0]))
    if not os.path.exists(path):
        raise CliUsageError("path_not_found", f"File not found: {path}")
    if os.path.isdir(path):
        raise CliUsageError("invalid_value", f"probe needs a file, not a folder: {path}")
    ext = Path(path).suffix.lower()
    size = os.path.getsize(path)
    base = {"file": path, "size_bytes": size, "supported": ext in (IMAGE_EXTS | VIDEO_EXTS)}
    if ext in IMAGE_EXTS:
        return {**base, "kind": "image", **_probe_image(path)}

    manager = _find_ffmpeg()
    if not manager.ffmpeg_path:
        raise _ffmpeg_missing()
    compressor = VideoCompressor(manager.ffmpeg_path, manager.ffprobe_path)
    streams = compressor.probe_streams(path)
    if not streams:
        raise CliError("probe_failed", "FFmpeg could not read any audio or video stream from this file.")
    duration = compressor.duration(path)
    video = first_video(streams)
    audio = [s for s in streams if s.get("type") == "audio"]
    subtitles = [s for s in streams if s.get("type") == "subtitle"]
    result: dict[str, Any] = {
        **base,
        "kind": "video" if video else ("audio" if audio else "other"),
        "duration_seconds": round(duration, 3) if duration > 0 else None,
        "bit_rate": int(size * 8 / duration) if duration > 0 else None,
        "video": None,
        "audio": [{"codec": s.get("codec")} for s in audio],
        "subtitles": [{"codec": s.get("codec")} for s in subtitles],
        "streams": len(streams),
    }
    if video:
        fps = video.get("fps")
        result["video"] = {
            "codec": video.get("codec"), "width": video.get("width"), "height": video.get("height"),
            "fps": round(float(fps), 3) if fps else None, "pix_fmt": video.get("pix_fmt"),
            "rotated": bool(video.get("rotated")),
        }
    return result


# --------------------------------------------------------------------------------------------- profiles / encoders
def _profiles(ctx) -> dict:
    from .utils.locales import t

    rows = []
    for name in PROFILE_NAMES:
        spec = PROFILES[name]
        rows.append({
            "name": name,
            "label": t(f"profile_{name}", "en"),
            "default": name == DEFAULT_PROFILE,
            "codec": spec["codec"],
            "crf": spec["crf"],
            "bitrate": spec["bitrate"],
            "preset": DEFAULT_PRESET,
            "res": _video_label(spec["video_res"]),
            "video_max_width": parse_video_res(spec["video_res"]),
            "image_res": _image_label(spec["image_res"]),
            "image_max_size": parse_image_res(spec["image_res"]),
            "image_quality": "auto",
            "image_quality_fixed": spec["image_quality"],
            "audio_bitrate": spec["audio"],
            "fps": "original",
            "gpu": "auto",
        })
    return {
        "profiles": rows,
        "notes": [
            "image_quality 'auto' picks the JPEG/WebP quality from the file size (78 to 90); --image-quality N sets "
            "a fixed value. image_quality_fixed is what the window uses when Automatic Image Quality is turned off.",
            "Videos are never upscaled: video_max_width only limits wider sources. Images keep their aspect ratio "
            "inside image_max_size x image_max_size.",
        ],
    }


def _encoders(ctx) -> dict:
    from .core.gpu_detector import ENCODER_MAP, GpuDetector, encoder_listed, families_for_platform

    manager = _find_ffmpeg()
    if not manager.ffmpeg_path:
        raise _ffmpeg_missing()
    ff = manager.ffmpeg_path
    detector = GpuDetector(ff).detect()
    available = detector.available_families()
    rows = []
    for family in families_for_platform():
        for codec, encoder in ENCODER_MAP[family].items():
            works = family in available and detector.supports(family, codec)
            rows.append({"family": family, "codec": codec, "encoder": encoder, "available": bool(works)})
    av1_cpu = next((name for name in ("libsvtav1", "libaom-av1") if encoder_listed(ff, name)), None)
    card = detector.selected_card
    return {
        "ffmpeg": ff,
        "auto": detector.selected_family,
        "auto_gpu": card.name if card is not None and detector.selected_family != "cpu" else None,
        "families": available,
        "gpus": [
            {"name": c.name, "vendor": c.vendor, "vram_mb": c.vram_mb, "dedicated": c.dedicated}
            for c in detector.cards
        ],
        "encoders": rows,
        "cpu_encoders": {
            "h264": "libx264" if encoder_listed(ff, "libx264") else None,
            "hevc": "libx265" if encoder_listed(ff, "libx265") else None,
            "av1": av1_cpu,
        },
        "av1": detector.compute_av1_routes(),
    }


# --------------------------------------------------------------------------------------------- komut tablosu
def build_commands() -> list[Command]:
    p = PROGRAM
    return [
        Command(
            name="compress",
            summary="Compress photos and videos (files and/or folders) with the same engine as the window.",
            handler=_compress,
            arguments="<file-or-folder>...",
            arguments_help="Photos: jpg, jpeg, png, webp, heic, heif, avif, jxl. Videos: mp4, mov, mkv, avi, m4v.",
            min_args=1,
            max_args=None,
            options=[
                Option("--profile", "Preset values for codec, quality and size limits (see the profiles command).",
                       "NAME", PROFILE_NAMES, DEFAULT_PROFILE),
                Option("--out", "Output folder (created if missing; it must not be the folder of a source). "
                       "Default: a 'compressed' folder on the Desktop, named in the system language (the window "
                       "names it in its own display language instead).", "FOLDER"),
                Option("--codec", "Video codec. Default: the profile's codec (h264).", "CODEC", CODECS),
                Option("--crf", "Video quality on the x264 CRF scale, 0-51 (lower = better and bigger; the window "
                       "offers 18-32). It is mapped to each encoder's own scale. Default: the profile's value.",
                       "N", convert=_crf),
                Option("--res", "Largest video width: 720p (1280), 1080p (1920), 1440p (2560), original, or a "
                       "width in pixels from 240 to 7680 (rounded down to an even number, as in the window). "
                       "Default: the profile's value.", "SIZE", convert=_video_res),
                Option("--image-res", "Largest photo width and height: 1920, 2400, 3840, original, or a size in "
                       "pixels from 100 to 10000. Default: the profile's value.", "SIZE", convert=_image_res),
                Option("--image-quality", "Photo quality 1-100, or auto (from the file size). Default: auto.",
                       "N", convert=_image_quality),
                Option("--gpu", "Video encoder family. auto picks the best working GPU encoder and falls back to "
                       "the CPU. Default: auto.", "MODE", GPU_CHOICES, "auto"),
                Option("--remove-audio", "Drop the audio track from videos."),
                Option("--target-size", "Largest size of every output file: discord (10 MB), email (20 MB), "
                       "whatsapp (64 MB), off, or a size such as 25MB, 8.5MB or 500KB (a bare number is MB). Videos "
                       "larger than the limit get a bit rate that fits (two passes with the CPU H.264 encoder) and, "
                       "when the bit rate is low, a lower resolution and 30 fps; smaller videos are compressed "
                       "normally. Photos lose quality first, then size. 1 MB = 1,000,000 bytes. Default: off.",
                       "SIZE", convert=_target_size),
                Option("--image-format", "Photo output format. original keeps each photo's format (HEIC and PNG "
                       "without transparency become JPEG); jpeg, webp, avif and jxl convert every photo (transparent "
                       "areas become white in JPEG). Default: original.", "FORMAT", IMAGE_FORMATS, "original"),
                Option("--metadata", "keep: EXIF, color profile and, for videos, the capture date stay. "
                       "strip-location: GPS/location is removed from photos and videos, the rest stays. strip-all: "
                       "all EXIF and video metadata is removed; the color profile stays. Default: keep.", "MODE",
                       tuple(METADATA_CHOICES), "keep"),
                Option("--subfolders", "Also process files in subfolders of the given folders (the folder layout "
                       "is kept in the output)."),
            ],
            examples=[
                f"{p} --cli compress \"D:\\Videos\\clip.mp4\" --out \"D:\\Small\"",
                f"{p} --cli compress \"D:\\Phone\" --subfolders --profile fast --out \"D:\\Small\"",
                f"{p} --cli compress a.mov b.jpg --codec hevc --crf 26 --res 1080p --gpu auto --result result.json",
                f"{p} --cli compress \"D:\\Videos\\clip.mp4\" --target-size discord --metadata strip-location",
                f"{p} --cli compress \"D:\\Photos\" --image-format webp --target-size 500KB --out \"D:\\Web\"",
            ],
            result=(
                "Progress lines (event=progress) by stage: prepare, start, file_start, file_progress (videos: "
                "percent, eta_seconds), file_done; each also carries overall_percent and overall_eta_seconds. "
                "Result: output_dir, settings, files[] (input, output, kind, status ok|skipped|failed|cancelled, "
                "input_bytes, output_bytes, saved_bytes, ratio = output/input, saved_percent, seconds; videos: "
                "method, encoder, kept_original, fit (when --target-size re-encoded it: target_bytes, video_kbps, "
                "audio_kbps, max_width, fps, attempts, two_pass); skipped: reason; failed: error), totals, optional "
                "warnings. If any "
                "file failed: ok=false, error.code files_failed, with the same fields."
            ),
        ),
        Command(
            name="probe",
            summary="Show what a media file contains: duration, codec, resolution, bit rate, size.",
            handler=_probe,
            arguments="<file>",
            min_args=1,
            max_args=1,
            examples=[f"{p} --cli probe \"D:\\Videos\\clip.mp4\"", f"{p} --cli probe photo.heic"],
            result=(
                "file, size_bytes, kind (video|audio|image|other), supported (compress accepts it). Videos: "
                "duration_seconds, bit_rate (bits per second, whole file), video {codec, width, height, fps, "
                "pix_fmt, rotated}, audio[] {codec}, subtitles[] {codec}, streams. Images: format, width, height, "
                "mode, exif_orientation, frames."
            ),
        ),
        Command(
            name="profiles",
            summary="List the compression profiles with their exact settings.",
            handler=_profiles,
            examples=[f"{p} --cli profiles"],
            result="profiles[] {name, label, default, codec, crf, bitrate, preset, res, video_max_width, image_res, "
                   "image_max_size, image_quality, image_quality_fixed, audio_bitrate, fps, gpu}, notes.",
        ),
        Command(
            name="encoders",
            summary="List the video encoders that work on this PC (GPU and CPU).",
            handler=_encoders,
            examples=[f"{p} --cli encoders"],
            result=(
                "ffmpeg (path), auto (family that --gpu auto uses), auto_gpu, families (working families, cpu "
                "last), gpus[] {name, vendor, vram_mb, dedicated}, encoders[] {family, codec, encoder, available}, "
                "cpu_encoders {h264, hevc, av1}, av1 {family: gpu|svt|aom|none} (how AV1 would be encoded)."
            ),
        ),
    ]


def _log_internal_error(exc: BaseException) -> None:
    from .utils.logger import log_error

    log_error("Komut satırı beklenmeyen hata", exc)


def main(argv: list[str], writer=None) -> int:
    """``--cli`` sonrasındaki argümanlar -> çıkış kodu (0 başarı, 1 iş hatası, 2 kullanım hatası)."""
    return run(
        argv, app=APP_ID, version=VERSION, program=PROGRAM, description=DESCRIPTION, commands=build_commands(),
        writer=writer, notes=NOTES, on_internal_error=_log_internal_error,
    )
