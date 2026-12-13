"""Komut satiri, paketlenmis gercek exe ile uctan uca (Windows).

Yalnizca MC_CLI_EXE ortam degiskeni derlenmis MediaCompressor.exe'yi gosterdiginde calisir; yoksa atlanir:

    set MC_CLI_EXE=<dist>\\MediaCompressor.exe && python -m unittest tests.test_cli_exe

Denetlenenler: borulu stdout'ta JSON satirlari ve cikis kodlari, --result dosyasi, gercek bir sikistirma, calisan
surecte Qt6Widgets/Qt6Gui DLL'lerinin hic yuklenmemesi ve gorunur pencere olmamasi, tek kopya kilidi tutulurken de
calismasi, Katilimsiz adli kopyanin --cli ile kurulum yapmamasi, terminalden cagrida ust konsola yazmasi, terminalde
Ctrl+C ile (cikti dosyaya yonlendirilmisken de) ve cagiranin exe'yi sonlandirmasiyla temiz iptal. Terminal denemeleri gizli bir konsolda (CREATE_NO_WINDOW)
calisan yardimci betikle yapilir; masaustunde hicbir pencere acilmaz, kayit defterine yazilmaz.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
from _support import TempDirTestCase, make_image  # noqa: E402

EXE = os.environ.get("MC_CLI_EXE", "")
FFMPEG = shutil.which("ffmpeg")
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
START_LIMIT = 30.0  # tek dosya exe'nin acilip sonucu yazmasi icin genis ust sinir (sn)

# Gizli konsolda calisan yardimci: exe'yi baslatir, surec agacini, yuklu modulleri ve pencereleri inceler.
_HARNESS = r'''
import ctypes, json, os, subprocess, sys, time
from ctypes import wintypes

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32", use_last_error=True)
INVALID = ctypes.c_void_p(-1).value


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD), ("th32ProcessID", wintypes.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", wintypes.DWORD),
                ("cntThreads", wintypes.DWORD), ("th32ParentProcessID", wintypes.DWORD),
                ("pcPriClassBase", ctypes.c_long), ("dwFlags", wintypes.DWORD), ("szExeFile", wintypes.WCHAR * 260)]


class MODULEENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", wintypes.DWORD), ("th32ModuleID", wintypes.DWORD), ("th32ProcessID", wintypes.DWORD),
                ("GlblcntUsage", wintypes.DWORD), ("ProccntUsage", wintypes.DWORD),
                ("modBaseAddr", ctypes.c_void_p), ("modBaseSize", wintypes.DWORD), ("hModule", wintypes.HMODULE),
                ("szModule", wintypes.WCHAR * 256), ("szExePath", wintypes.WCHAR * 260)]


k32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
k32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
k32.Process32FirstW.argtypes = k32.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
k32.Module32FirstW.argtypes = k32.Module32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(MODULEENTRY32W)]
k32.CloseHandle.argtypes = [wintypes.HANDLE]
k32.CreateFileW.restype = wintypes.HANDLE
k32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD,
                            wintypes.DWORD, wintypes.HANDLE]


def processes():
    snap = k32.CreateToolhelp32Snapshot(0x2, 0)
    out = {}
    entry = PROCESSENTRY32W()
    entry.dwSize = ctypes.sizeof(entry)
    ok = k32.Process32FirstW(snap, ctypes.byref(entry))
    while ok:
        out[entry.th32ProcessID] = (entry.th32ParentProcessID, entry.szExeFile)
        ok = k32.Process32NextW(snap, ctypes.byref(entry))
    k32.CloseHandle(snap)
    return out


def descendants(pid):
    table = processes()
    found, frontier = [], [pid]
    while frontier:
        parent = frontier.pop()
        for child, (ppid, name) in table.items():
            if ppid == parent and child not in found:
                found.append(child)
                frontier.append(child)
    return [(p, table[p][1]) for p in found]


def modules(pid):
    for _ in range(20):
        snap = k32.CreateToolhelp32Snapshot(0x8 | 0x10, pid)
        if snap and snap != INVALID:
            break
        time.sleep(0.05)
    else:
        return None
    names = []
    entry = MODULEENTRY32W()
    entry.dwSize = ctypes.sizeof(entry)
    ok = k32.Module32FirstW(snap, ctypes.byref(entry))
    while ok:
        names.append(entry.szModule.lower())
        if entry.szModule.lower() == "python313.dll":
            report["extraction_dir"] = os.path.dirname(entry.szExePath)
        ok = k32.Module32NextW(snap, ctypes.byref(entry))
    k32.CloseHandle(snap)
    return names


def visible_windows(pids):
    found = []
    proc = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def cb(hwnd, _):
        owner = wintypes.DWORD()
        u32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value in pids and u32.IsWindowVisible(hwnd):
            found.append(owner.value)
        return True

    u32.EnumWindows(proc(cb), 0)
    return found


class COORD(ctypes.Structure):
    _fields_ = [("X", ctypes.c_short), ("Y", ctypes.c_short)]


class INFO(ctypes.Structure):
    _fields_ = [("dwSize", COORD), ("dwCursorPosition", COORD), ("wAttributes", wintypes.WORD),
                ("srWindow", ctypes.c_short * 4), ("dwMaximumWindowSize", COORD)]


k32.SetConsoleScreenBufferSize.argtypes = [wintypes.HANDLE, COORD]


def widen_console():
    """Uzun JSON satirlari konsolda bolunmesin: tampon 4000 sutun."""
    handle = k32.CreateFileW("CONOUT$", 0xC0000000, 3, None, 3, 0, None)
    k32.SetConsoleScreenBufferSize(handle, COORD(4000, 400))
    k32.CloseHandle(handle)


def console_text():
    handle = k32.CreateFileW("CONOUT$", 0xC0000000, 3, None, 3, 0, None)
    if not handle or handle == INVALID:
        return None
    info = INFO()
    k32.GetConsoleScreenBufferInfo(handle, ctypes.byref(info))
    width, height = info.dwSize.X, info.dwCursorPosition.Y + 1
    buf = ctypes.create_unicode_buffer(width * height)
    read = wintypes.DWORD()
    k32.ReadConsoleOutputCharacterW(handle, buf, width * height, COORD(0, 0), ctypes.byref(read))
    k32.CloseHandle(handle)
    text = buf.value[: read.value]
    return [text[i:i + width].rstrip() for i in range(0, len(text), width)]


mode, report_path, exe = sys.argv[1], sys.argv[2], sys.argv[3]
args = sys.argv[4:]
report = {}
widen_console()
if mode == "console":
    # Hicbir sey yonlendirilmez: pencere alt sistemli exe'nin std tanitici yok -> ust konsola baglanmali.
    t0 = time.time()
    report["code"] = subprocess.run([exe] + args, timeout=180).returncode
    report["seconds"] = time.time() - t0
    report["console"] = console_text()
elif mode == "console_ctrl_c":
    # Terminalde calisan is + Ctrl+C: exe ilk satirda konsola baglanir, Ctrl+C ona ulasir.
    out_dir = args[args.index("--out") + 1]
    proc = subprocess.Popen([exe] + args)
    deadline = time.time() + 120
    while time.time() < deadline and proc.poll() is None:
        rows = console_text() or []
        if any('"stage":"file_progress"' in r and '"percent":0.0' not in r for r in rows):
            break
        time.sleep(0.2)
    k32.SetConsoleCtrlHandler(None, True)  # bu yardimci Ctrl+C'yi yok saysin (exe zaten baslatildi)
    sent = time.time()
    k32.GenerateConsoleCtrlEvent(0, 0)
    report["code"] = proc.wait(120)
    report["after_ctrl_c"] = time.time() - sent
    report["console"] = console_text()
    report["out_files"] = sorted(os.listdir(out_dir)) if os.path.isdir(out_dir) else None
elif mode == "redirect_ctrl_c":
    # Terminalde "> dosya" ile calisan is + Ctrl+C: cikti dosyaya gider, exe konsola yalnizca olaylar icin baglanir.
    out_dir = args[args.index("--out") + 1]
    log_path = report_path + ".jsonl"
    with open(log_path, "wb") as fh:
        proc = subprocess.Popen([exe] + args, stdout=fh)
        deadline = time.time() + 120
        while time.time() < deadline and proc.poll() is None:
            with open(log_path, "rb") as reader:
                rows = reader.read().decode("utf-8", "replace").splitlines()
            if any('"stage":"file_progress"' in r and '"percent":0.0' not in r for r in rows):
                break
            time.sleep(0.2)
        k32.SetConsoleCtrlHandler(None, True)
        sent = time.time()
        k32.GenerateConsoleCtrlEvent(0, 0)
        report["code"] = proc.wait(120)
        report["after_ctrl_c"] = time.time() - sent
    with open(log_path, "rb") as reader:
        report["raw_ascii"] = reader.read().isascii()
    with open(log_path, encoding="utf-8") as reader:
        report["lines"] = [json.loads(row) for row in reader.read().splitlines() if row.strip()]
    report["out_files"] = sorted(os.listdir(out_dir)) if os.path.isdir(out_dir) else None
elif mode == "inspect_and_kill":
    out_dir = args[args.index("--out") + 1]
    proc = subprocess.Popen([exe] + args, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL,
                            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
    lines, sent = [], None
    for raw in proc.stdout:
        obj = json.loads(raw)
        lines.append(obj)
        if sent is None and obj.get("stage") == "file_progress" and obj.get("percent", 0) > 0:
            tree = descendants(proc.pid)
            report["tree"] = tree
            own = os.path.basename(exe).lower()
            report["modules"] = {str(p): modules(p) for p, name in tree if name.lower() == own}
            report["visible_windows"] = visible_windows({proc.pid} | {p for p, _ in tree})
            sent = time.time()
            proc.kill()  # cagiranin zaman asimi gibi: yalnizca baslattigi sureci (tek dosya baslaticisi) sonlandirir
    proc.wait(120)
    report["after_kill"] = None if sent is None else time.time() - sent  # boru kapandi = asil program da bitti
    report["lines"] = lines
    time.sleep(0.5)
    report["left_over"] = [p for p, _ in report.get("tree", []) if p in processes()]
    report["out_files"] = sorted(os.listdir(out_dir)) if os.path.isdir(out_dir) else None
    extraction = report.get("extraction_dir")
    deadline = time.time() + 20
    while extraction and os.path.isdir(extraction) and time.time() < deadline:
        time.sleep(0.25)
    report["extraction_left"] = bool(extraction and os.path.isdir(extraction))
with open(report_path, "w", encoding="utf-8") as fh:
    json.dump(report, fh)
'''


def _run_exe(*args: str, env=None, timeout=180) -> tuple[int, list[dict], bytes, float]:
    t0 = time.time()
    proc = subprocess.run([EXE, *args], capture_output=True, stdin=subprocess.DEVNULL, env=env, timeout=timeout,
                          creationflags=NO_WINDOW)
    elapsed = time.time() - t0
    lines = [json.loads(line) for line in proc.stdout.decode("utf-8").splitlines()]
    return proc.returncode, lines, proc.stdout, elapsed


@unittest.skipUnless(sys.platform == "win32" and EXE and os.path.isfile(EXE), "set MC_CLI_EXE to the built exe")
class PackagedCliTests(TempDirTestCase):
    def _harness(self, mode: str, *args: str) -> dict:
        script = self.tmp / "harness.py"
        script.write_text(_HARNESS, encoding="utf-8")
        report = self.tmp / f"harness_{mode}.json"
        subprocess.run([sys.executable, "-I", "-B", str(script), mode, str(report), EXE, *args], timeout=300,
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       creationflags=NO_WINDOW)
        return json.loads(report.read_text(encoding="utf-8"))

    def test_version_piped_is_one_lf_json_line_and_quick(self):
        code, lines, raw, elapsed = _run_exe("--cli", "version")
        self.assertEqual(code, 0)
        self.assertEqual(len(lines), 1)
        self.assertEqual((lines[0]["ok"], lines[0]["command"], lines[0]["app"]), (True, "version", "MediaCompressor"))
        self.assertTrue(raw.endswith(b"}\n") and b"\r" not in raw)
        self.assertLess(elapsed, START_LIMIT)

    def test_help_and_exit_codes(self):
        code, lines, _, _ = _run_exe("--cli", "help")
        self.assertEqual(code, 0)
        self.assertEqual([c["name"] for c in lines[-1]["commands"]],
                         ["compress", "probe", "profiles", "encoders", "help", "version"])
        code, lines, _, _ = _run_exe("--cli", "compress", "--codec", "vp9", "x")
        self.assertEqual((code, lines[-1]["error"]["code"]), (2, "invalid_value"))
        code, lines, _, _ = _run_exe("--cli", "probe", str(self.tmp / "missing.mp4"))
        self.assertEqual((code, lines[-1]["error"]["code"]), (2, "path_not_found"))
        empty = self.tmp / "empty"
        empty.mkdir()
        code, lines, _, _ = _run_exe("--cli", "compress", str(empty), "--out", str(self.tmp / "o"))
        self.assertEqual((code, lines[-1]["error"]["code"]), (1, "no_files"))

    def test_result_file_and_turkish_paths(self):
        src = make_image(self.tmp / "giriş çğü" / "fotoğraf.jpg", size=(800, 600), quality=98)
        result = self.tmp / "sonuç.json"
        code, lines, raw, _ = _run_exe("--cli", "compress", src, "--out", str(self.tmp / "çıktı"), "--result",
                                       str(result))
        self.assertEqual(code, 0, lines[-1])
        self.assertTrue(raw.isascii(), "stdout is ASCII (Windows PowerShell 5.1 reads it correctly)")
        self.assertIn("çıktı", result.read_text(encoding="utf-8"), "the result file stays readable UTF-8")
        self.assertEqual(json.loads(result.read_text(encoding="utf-8")), lines[-1])
        out = lines[-1]["files"][0]["output"]
        self.assertEqual(out, str(self.tmp / "çıktı" / "fotoğraf.jpg"))
        self.assertTrue(os.path.isfile(out))

    @unittest.skipUnless(FFMPEG, "ffmpeg not on PATH")
    def test_real_compress_and_probe(self):
        clip = self.tmp / "klip.mp4"
        subprocess.run([FFMPEG, "-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                        "testsrc2=size=1280x720:rate=30:duration=3", "-f", "lavfi", "-i", "sine=duration=3",
                        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "8", "-pix_fmt", "yuv420p", "-c:a", "aac",
                        "-shortest", str(clip)], check=True, timeout=120, stdin=subprocess.DEVNULL,
                       creationflags=NO_WINDOW)
        photo = make_image(self.tmp / "p.jpg", size=(1200, 900), quality=98)
        code, lines, _, _ = _run_exe("--cli", "compress", str(clip), photo, "--out", str(self.tmp / "out"))
        self.assertEqual(code, 0, lines[-1])
        result = lines[-1]
        self.assertEqual([f["status"] for f in result["files"]], ["ok", "ok"])
        self.assertEqual(result["totals"]["ok"], 2)
        for f in result["files"]:
            self.assertTrue(os.path.isfile(f["output"]))
        stages = {line.get("stage") for line in lines[:-1]}
        self.assertTrue({"start", "file_start", "file_done"} <= stages, stages)
        code, lines, _, _ = _run_exe("--cli", "probe", result["files"][0]["output"])
        self.assertEqual((code, lines[-1]["kind"], lines[-1]["video"]["width"]), (0, "video", 1280))
        code, lines, _, _ = _run_exe("--cli", "encoders")
        self.assertEqual(code, 0)
        self.assertIn("cpu", lines[-1]["families"])

    def test_works_while_the_single_instance_lock_is_held(self):
        from PyQt6.QtCore import QLockFile

        temp = self.tmp / "temp"
        temp.mkdir()
        lock = QLockFile(str(temp / "MediaCompressor.lock"))
        self.assertTrue(lock.tryLock(100))
        self.addCleanup(lock.unlock)
        env = dict(os.environ, TEMP=str(temp), TMP=str(temp))
        code, lines, _, _ = _run_exe("--cli", "profiles", env=env)
        self.assertEqual(code, 0)
        self.assertEqual(len(lines[-1]["profiles"]), 3)

    def test_katilimsiz_named_copy_does_not_install_in_cli_mode(self):
        copy = self.tmp / "MediaCompressor-Katılımsız.exe"
        shutil.copy2(EXE, copy)
        root = self.tmp / "kok"
        root.mkdir()
        env = dict(os.environ, TEKTIK_TEST_KOK=str(root))
        t0 = time.time()
        proc = subprocess.run([str(copy), "--cli", "version"], capture_output=True, stdin=subprocess.DEVNULL,
                              env=env, timeout=180, creationflags=NO_WINDOW)
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(json.loads(proc.stdout)["command"], "version")
        self.assertLess(time.time() - t0, START_LIMIT)
        self.assertEqual([str(p) for p in root.rglob("*")], [], "nothing installed, no shortcut, no ledger")

    def test_terminal_call_writes_to_the_parent_console(self):
        report = self._harness("console", "--cli", "version")
        self.assertEqual(report["code"], 0)
        rows = [row for row in report["console"] or [] if row.strip()]
        self.assertTrue(rows, "nothing reached the console")
        self.assertEqual(json.loads(rows[-1])["command"], "version")

    def _long_clip(self) -> Path:
        clip = self.tmp / "uzun.mp4"
        subprocess.run([FFMPEG, "-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                        "testsrc2=size=1920x1080:rate=30:duration=40", "-c:v", "libx264", "-preset", "ultrafast",
                        "-crf", "10", "-pix_fmt", "yuv420p", str(clip)], check=True, timeout=300,
                       stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        return clip

    @unittest.skipUnless(FFMPEG, "ffmpeg not on PATH")
    def test_ctrl_c_in_a_terminal_cancels_cleanly(self):
        out = self.tmp / "out"
        report = self._harness("console_ctrl_c", "--cli", "compress", str(self._long_clip()), "--gpu", "cpu",
                               "--out", str(out))
        self.assertEqual(report["code"], 1, report["console"])
        rows = [row for row in report["console"] or [] if row.startswith("{")]
        last = json.loads(rows[-1])
        self.assertEqual(last["error"]["code"], "cancelled")
        self.assertTrue(any('"stage":"file_progress"' in row for row in rows))
        self.assertLess(report["after_ctrl_c"], 15)
        self.assertEqual(report["out_files"], [], "the half-written output is removed")

    @unittest.skipUnless(FFMPEG, "ffmpeg not on PATH")
    def test_ctrl_c_cancels_even_when_the_output_is_redirected_to_a_file(self):
        out = self.tmp / "out"
        report = self._harness("redirect_ctrl_c", "--cli", "compress", str(self._long_clip()), "--gpu", "cpu",
                               "--out", str(out))
        self.assertEqual(report["code"], 1, report["lines"][-1:])
        self.assertTrue(report["raw_ascii"])
        self.assertEqual(report["lines"][-1]["error"]["code"], "cancelled")
        self.assertEqual(report["lines"][-1]["files"][0]["status"], "cancelled")
        self.assertLess(report["after_ctrl_c"], 15)
        self.assertEqual(report["out_files"], [], "the half-written output is removed")

    @unittest.skipUnless(FFMPEG, "ffmpeg not on PATH")
    def test_running_job_loads_no_qt_gui_shows_no_window_and_stops_when_killed(self):
        out = self.tmp / "out"
        report = self._harness("inspect_and_kill", "--cli", "compress", str(self._long_clip()), "--gpu", "cpu",
                               "--out", str(out))
        self.assertTrue(report.get("modules"), report)
        for pid, mods in report["modules"].items():
            self.assertIsNotNone(mods, f"modules of {pid} could not be read")
            if "python313.dll" not in mods:
                continue  # tek dosya exe'nin baslatici sureci
            self.assertIn("qt6core.dll", mods, "sanity: the worker's QtCore is loaded")
            self.assertNotIn("qt6widgets.dll", mods)
            self.assertNotIn("qt6gui.dll", mods)
        self.assertTrue(any("python313.dll" in (m or []) for m in report["modules"].values()), report["modules"])
        self.assertEqual(report["visible_windows"], [], "no visible window")
        last = report["lines"][-1]
        self.assertEqual(last["error"]["code"], "cancelled", "the result line still arrives")
        self.assertEqual(last["files"][0]["status"], "cancelled")
        self.assertLess(report["after_kill"], 15)
        self.assertEqual(report["out_files"], [], "the half-written output is removed")
        self.assertEqual(report["left_over"], [], "the app and its ffmpeg are gone")
        self.assertTrue(report.get("extraction_dir"), "sanity: the onefile extraction folder was seen")
        self.assertFalse(report["extraction_left"], "the orphaned extraction folder is removed")


if __name__ == "__main__":
    unittest.main()
