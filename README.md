<div align="center">

# MediaSlim

**Photos, videos and sounds as small as they can be without looking worse. On your own computer, no account, no limit.**

![License: MIT](https://img.shields.io/badge/license-MIT-blue)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-B7410E?logo=rust&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)

English | [Türkçe](README.tr.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light.webp">
  <img src="docs/images/mediacompressor-dark.webp" alt="The list with what every file will become, and the settings beside it" width="860">
</picture>

</div>

MediaSlim (called Media Compressor until version 2.0; the file is still named `MediaCompressor.exe`) is a Windows desktop app. Drop files or whole folders on it and every row says at once how small the file
will become; press **Start** and it is done. The originals stay as they are.

Version 2 is a rewrite in Rust (Tauri 2 with a Svelte 5 interface). It keeps the settings of version 1.

> The pictures on this page show made-up file names and sizes; the interface is available in Turkish and English.

## Highlights

- **Smart quality.** There is no number to guess. Each photo is encoded until a perceptual score
  ([SSIMULACRA 2](https://github.com/cloudinary/ssimulacra2)) says that the difference cannot be seen at normal size; of
  each video a few short pieces are tried and scored, and the encoder's quality is chosen for that video. Three levels:
  Small, Balanced, Nearly Lossless.
- **You know before you start.** The list shows the size every file will have. A file that would not get smaller is marked,
  and stays as it is.
- **Compare first.** Original and result under one slider, for photos and for a playing piece of a video, with zoom. The
  other photo formats show what they would weigh, and one click applies the choice to all files or only to this one.
- **Ready settings** for WhatsApp, e-mail, Discord, Instagram, web pages and archives, and your own.
- **Size limits that hold.** 10 MB, 20 MB, 64 MB or your own number: bit rate, resolution and frame rate are chosen for it.
- **Fast.** NVIDIA, AMD and Intel graphics cards encode the videos, several at once when the card can; photos use all
  processor cores at the same time. When a card refuses, the processor takes over by itself.
  While you use the PC for something else, it gives way to the other programs.
- **More than smaller.** Trim, turn a video into a GIF, an animated WebP or only its sound, convert HEIC to JPEG or anything
  to WebP, AVIF or JPEG XL, remove the location, make HDR videos play on ordinary screens.
- **By itself, if you like.** A watched folder, an entry in File Explorer's right-click menu, and *When Done*: sleep or shut
  down.
- **Two designs**, Neumorphic and Glass, each in light, dark or system theme, with ten accent colors.
- **A command line** for scripts and AI agents (`--cli`, JSON Lines).

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark-karsilastir.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light-karsilastir.webp">
  <img src="docs/images/mediacompressor-dark-karsilastir.webp" alt="Before and after under one slider; the other formats and their sizes on the right" width="860">
</picture>
</div>

## Features

### Photos

| | |
|---|---|
| Reads | JPEG, PNG, WebP, HEIC / HEIF, AVIF, JPEG XL, BMP, TIFF |
| Writes | The same format, or JPEG, PNG, WebP, AVIF or JPEG XL. HEIC, BMP and TIFF become JPEG when the format is to stay the same. Screenshots and drawings stay sharp: they become a small PNG when that is better than a JPEG. |
| Quality | Smart (three levels) or a number from 1 to 100. When a photo cannot get smaller by encoding it again, a JPEG is packed better without touching a pixel. |
| Size | The longest edge: 1080p to 4K, your own number, or the original's. Nothing is ever enlarged. |
| Metadata | Keep everything, remove only the location, or remove everything. Colour profiles always stay, and the orientation is applied. |

### Videos

| | |
|---|---|
| Reads | MP4, MOV, MKV, AVI, M4V, WebM, WMV, FLV, MPEG, MTS / M2TS / TS, 3GP and animated GIF |
| Codec | H.264 (plays everywhere), HEVC (smaller), AV1 (smallest) |
| Quality | Smart (three levels), or a quality number, or a fixed bit rate |
| Size | 480p to 4K, your own number, or the original's. It limits the longest edge, so an upright phone video keeps its shape |
| Frames | At most 60, 30, 25, 24 per second or your own number |
| Sound | Copied when it is small already; otherwise AAC with the bit rate you choose; or removed |
| Result | Video, only the sound, a GIF or an animated WebP. Each file can have its own |
| HDR | Kept in HEVC and AV1; converted properly to ordinary colours for H.264 |

### Sounds

MP3, M4A, AAC, WAV, FLAC, OGG, Opus, WMA and AIFF become AAC, MP3 or Opus, or stay what they are at a smaller bit rate.

### The list

| | |
|---|---|
| Adding | Drag and drop, **Add Files**, **Add Folder**, Ctrl+V for copied files and pictures, or File Explorer's right-click menu (off by default) |
| Large lists | Thousands of files are fine; search, filters and four orders |
| Exceptions | Size, format, quality, sound and trim can be set for single files. *Start Only These* does what it says |
| While it runs | Pause and continue, stop one file or all, add more files. The time left is reckoned from measured speeds |
| Afterwards | Open the folder, copy all results or drag them out of the window, try the failed ones again |
| Where it goes | A folder on the Desktop, a folder of your choice, beside the original with an addition to the name, or in place of the original, which then goes to the Recycle Bin |

A result gets its own name only when it is complete. A file that is already there is skipped or gets a number, as you like.
File dates can be kept.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark-calisiyor.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light-calisiyor.webp">
  <img src="docs/images/mediacompressor-dark-calisiyor.webp" alt="A run in progress" width="860">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark-cam.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light-cam.webp">
  <img src="docs/images/mediacompressor-dark-cam.webp" alt="The Glass design" width="860">
</picture>
</div>

## Installation

**Official binary.** Download `MediaCompressor.exe` from [macik.com.tr](https://macik.com.tr). It is a single file and needs
no installer. Put it in a folder you can write to (for example the Desktop) so that updates can replace it. It needs the
Microsoft Edge WebView2 Runtime, which Windows 11 and current Windows 10 already have.

Each [GitHub release](https://github.com/Aseloth99/mediacompressor/releases/latest) also carries an exe built from this
repository's source at that version's tag. It takes its updates from the same channel as the official build.

**Unattended install:** the same exe saved as `MediaCompressor-Katılımsız.exe` (any file name containing "Katılımsız" or
"Katilimsiz" works) installs MediaSlim for the current user when opened, without questions or administrator rights:
it goes to `%LOCALAPPDATA%\Programs\MediaCompressor`, gets Start menu and desktop shortcuts and an entry in Settings > Apps,
where it can be removed (or `MediaCompressor.exe --kaldir`, with `--sessiz` for a silent removal). Under any other name the
exe runs as a portable app.

### ffmpeg

Photos need nothing else. Videos and sounds are done by [ffmpeg](https://ffmpeg.org), which is not part of this repository.
The app looks for `ffmpeg.exe` and `ffprobe.exe` on your `PATH`, then in its own folder
(`%LOCALAPPDATA%\MediaCompressor\ffmpeg`) and beside the exe. When there is none it offers to download the
"release-essentials" build from [gyan.dev](https://www.gyan.dev/ffmpeg/builds/) and checks it against the SHA-256 value
published next to it. Nothing is downloaded before you say so. Those builds carry their own licence terms.

Where things are stored:

| What | Where |
|---|---|
| Settings | `%APPDATA%\MediaCompressor\config.json` (the same file as version 1) |
| Log, pasted pictures, ffmpeg | `%LOCALAPPDATA%\MediaCompressor\` |
| Results | `compressed` on the Desktop (`sıkıştırılmış` when the interface is Turkish), unless you choose another place |

### Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl+O`, `Ctrl+Shift+O` | Add files, add a folder |
| `Ctrl+V` | Add what was copied |
| `Ctrl+A`, `Delete` | Choose all, remove the chosen ones from the list |
| `Ctrl+F` | Search the list |
| `Ctrl+Enter` | Start |
| `Ctrl+,` | Settings |
| `Ctrl+Q` | Quit (closing the window only hides it) |

## Updates and announcements

MediaSlim asks `https://macik.com.tr/api/updates/check` once a day whether a newer version exists (turn it off in
Settings → Updates, or press **Check for Updates** there). The request carries the app's name and its version, nothing else.

- The download address must use `https` and belong to `macik.com.tr`; the file must be a Windows program for this CPU and
  match the SHA-256 checksum the server sends.
- The running exe is replaced in place and the app restarts. If the new version fails to start twice, the previous one comes
  back and that version is not offered again.
- With **Install Updates Automatically** on, an update goes in by itself when nothing is being compressed and the window is
  closed. An update never interrupts a run unless you say so.

The server can also send an announcement: one line at the top of the window, plain text, gone for good once dismissed.

## Command line (for scripts and AI)

`MediaCompressor.exe --cli <command> [options]` works without opening a window: no tray icon, no notifications, no update
check. Every line on stdout is one JSON object: progress lines `{"event":"progress",...}` and, last, exactly one result,
`{"ok":true,...}` or `{"ok":false,"error":{"code":"...","message":"..."}}`. Keys are English. Exit codes: `0` success, `1` the
job failed, `2` wrong command, option or value. `--result FILE` also writes the result to a JSON file.

| Command | What it does |
| --- | --- |
| `compress <file or folder>... [options]` | The same engine as the window. `--profile`, `--level`, `--codec`, `--crf`, `--res`, `--fps`, `--image-format`, `--image-res`, `--image-quality`, `--audio-format`, `--make video\|audio\|gif\|webp`, `--trim START-END`, `--target-size`, `--metadata`, `--gpu`, `--remove-audio`, `--subfolders`; where to: `--out FOLDER` or `--beside`, `--on-exists skip\|rename` |
| `estimate <file or folder>...` | How small the files would become with these options; nothing is written |
| `probe <file>` | Duration, codec, resolution, bit rate, HDR, sound tracks |
| `profiles` | The ready settings with their exact values |
| `encoders` | The video encoders that work on this PC |
| `install-ffmpeg` | Downloads ffmpeg when there is none |
| `help [command]` | Every command, option and example, as JSON |
| `version` | The app version |

```powershell
PS> $r = .\MediaCompressor.exe --cli compress "D:\Holiday" --out D:\Small --profile web | Select-Object -Last 1 | ConvertFrom-Json
PS> $r.ok
True
```

In `cmd.exe`, use `start /wait` or pipe the output so that the shell waits for the result. `Ctrl+C` ends a run cleanly:
unfinished files are removed and the result reports `cancelled`.

## Building from source

Requirements: Windows 10 or 11, [Rust](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`; rustup
installs it by itself; like every Rust program on Windows it needs the C++ build tools of Visual Studio) and
[Node.js](https://nodejs.org) 22 or newer. The image encoders are compiled from their C sources; with
[NASM](https://www.nasm.us) on the `PATH` they use the faster assembly paths.

```powershell
git clone https://github.com/Aseloth99/mediacompressor.git
cd mediacompressor
npm ci
npm run build
cargo build --release -p mediacompressor --features custom-protocol
```

The program is `target\release\mediacompressor.exe`. For development, `npm run tauri dev` starts the interface with live
reload; `npm run dev` alone serves the interface in a browser with sample data. A development build keeps its settings and
data in a folder of its own and never updates itself.

Tests:

```powershell
cargo test --workspace
npm run check
npm test
```

| Folder | What is in it |
|---|---|
| `crates/mc-core` | Settings, ready settings, size targets, time left, file names |
| `crates/mc-image` | Reading, scoring and writing photos, metadata |
| `crates/mc-video` | ffmpeg: probing, encoder arguments, samples and their score, HDR, GIF, sounds |
| `crates/mc-engine` | The list and the run |
| `src-tauri` | The app: window, tray, notifications, File Explorer menu, updates, command line |
| `src` | The interface (Svelte 5) |

## License

[MIT](LICENSE)
