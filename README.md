# My Pocket Library · 我的口袋图书馆

My Pocket Library is a Gizlet app for children to read along with timed subtitles and listen offline. It syncs its library from an online catalogue at `pocketlibrary.cc` and keeps each profile's reading progress separate. The installer ships without media.

<p align="center">
  <img src="store/screenshots/shelf.png" width="48%" alt="The shelf, browsing a folder of picture books">&nbsp;
  <img src="store/screenshots/transcript.png" width="48%" alt="Reading along with timed subtitles">
  <br>
  <img src="store/screenshots/reader.png" width="48%" alt="A picture book page reading aloud">&nbsp;
  <img src="store/screenshots/listen.png" width="48%" alt="Listening to a book's page tracks">
</p>

## Features

- **Browse the shelf.** Browse the cover carousel or choose chapters from a vertical list when they share an album cover. X searches titles, tags and levels. The synced directory structure follows the [library format](docs/library-format.md) ([中文](docs/library-format.zh-CN.md)).
- **Download for offline use.** On first launch (or via **Update catalogue** in Settings), the app syncs `https://pocketlibrary.cc/my-pocket-library/pocket-dir.json` into `library/`, storing titles, descriptions and covers alongside the shelf tree. Download an episode or a whole album and play it offline.
- **Read along.** A picture book (one track a page) plays each page and turns it when the audio ends. A textbook plays a page's parts on A. Whole page or fit-width scrolling, 1×/0.75×/0.5× speed with the pitch kept, and repeat.
- **Read the words.** A talk or story with `subtitles.srt` shows its lines in time with the audio, the one being spoken large; one with only `article.txt` scrolls along. Their PDFs are left for printing.
- **Listen.** Y plays an album, a book's audio or a video's sound in order. After a few seconds the screen locks and the backlight turns off while it plays. Volume keys work while locked; any other button, the power key included, lights the screen with "Hold A to unlock", and holding A for two seconds unlocks. A bedtime timer fades out and puts the handheld to sleep.
- **Watch.** Full-screen video, continuing to the next and resuming where it stopped.
- **Progress per profile.** Position, percentage, finished and how often, first and last opened, time spent in all and per mode, kept in the profile's save folder as an append-only log. Items are known by content, so progress follows renamed and moved files and survives deletion.

## Convert a folder with an agent

Give a coding agent that can open GitHub URLs the [library skill](https://github.com/idy/my-pocket-library/tree/main/skill/shelf-library). It previews the layout, uses optional JSON hints, and builds and checks a new library from your local files.

> 用 https://github.com/idy/my-pocket-library/tree/main/skill/shelf-library 这个 skill 将我的目录 `./xxx` 转换为「我的口袋图书馆」的格式。

This example writes to `./xxx-shelf` next to `./xxx`. You can specify a different output path or provide a hints JSON file in the same request. See the [manual commands and hints format](tools/README.md) if you prefer to run the tools yourself.

## Controls

| Handheld | Keyboard | Does |
| --- | --- | --- |
| D-pad | Arrows or WASD | Move; turn pages (Left/Right) and scroll (Up/Down) in a book; previous and next line of subtitles; seek ±10 s while playing |
| A | Space, Enter or K | Open; play or pause; hold 2 s to unlock |
| B | Backspace or J | Back within the library |
| Fn | Close the window | Exit to the Launcher |
| X | I | Search on the shelf (type directly on desktop keyboards); elsewhere options: display, speed, repeat, auto turn, bedtime |
| Y | U | Listen with the screen locking |
| L / R | Q / E | Ten covers at a time on the shelf; previous and next track |
| Volume | `-` / `=` | Volume, also while locked (desktop, when unbound in `GIZLET_INPUT_CONFIG`) |
| Power | Any non-volume key (e.g. P / Start) | Lights the locked screen |

Controls follow [gizlet/device-input](https://github.com/gizlet/device-input): custom mappings from `GIZLET_INPUT_CONFIG` and the Launcher's A/B swap setting (`GIZLET_SWAP_AB`) apply automatically. The UI is in English or Simplified Chinese from `GIZLET_LANG`.

## Supported platforms

My Pocket Library ships self-contained packages for four targets in `gizlet.toml`:

| Platform | Target | Tier | Playback & PDF |
| --- | --- | --- | --- |
| Gizlet OS (R36S, R36MAX2) | `aarch64-unknown-linux-gnu` | `lite` | Gizlet runtime 1 GStreamer + bundled PDFium |
| macOS (Apple silicon) | `aarch64-apple-darwin` | `full` | Native AVFoundation (no external installs) + bundled PDFium |
| macOS (Intel) | `x86_64-apple-darwin` | `full` | Native AVFoundation (no external installs) + bundled PDFium |
| Windows x64 | `x86_64-pc-windows-msvc` | `full` | Native Media Foundation (static CRT, no VC++ redistributable) + bundled PDFium |

On desktop platforms, the window is resizable with HiDPI support and fills any screen ratio edge-to-edge without letterboxing. Optional GStreamer libraries are still used as a fallback on desktop for formats native players do not decode (such as `.ogg`/`.opus`/`.mkv`).

No browser (`wasm32-unknown-emscripten`) package is shipped: My Pocket Library caches media offline on disk, renders PDFs with native PDFium, and fetches external library catalogs blocked by the web player's Content-Security-Policy.

## Requirements on the handheld

Gizlet OS with runtime 1, which carries raylib and GStreamer with FFmpeg's decoders. Keeping the screen off while playing, and keeping the handheld from its idle sleep while a video or book audio plays, use the power service's `/run/gizlet/power.sock` (`awake`, `screen off`, `screen on`, `release`, `sleep`; held for as long as the connection is open), added in [gizlet/os#91](https://github.com/gizlet/os/pull/91). On a Gizlet OS without it, the locked screen is drawn black with the backlight on, and the handheld sleeps after its idle time.

## Develop

| Tool | Version | For |
| --- | --- | --- |
| Rust | 1.88 or newer | Everything |
| CMake and a C/C++ compiler | | Desktop raylib (`raylib-sys`) and native macOS/Windows media bridge |
| GStreamer 1.x (optional on macOS/Windows) | | Playback on Linux desktops (`apt install gstreamer1.0-plugins-good gstreamer1.0-libav`), or fallback for `.ogg`/`.mkv` on macOS/Windows |
| zig | 0.17.1 | The Gizlet OS cross-build |
| Python | 3.11 or newer, or `uv` | Packaging (`PYTHON` names another interpreter) |
| ffmpeg | | `tools/make-samples.py` and `tools/normalize.py` |

```sh
./scripts/dev.sh run      # desktop window; fetches PDFium into vendor/ first
./scripts/dev.sh build
./scripts/dev.sh test     # unit tests without raylib, then the UI build
GIZLET_RAYLIB_LIB=/path/to/gizlet-os/bazel-bin/runtime ./scripts/dev.sh package
./scripts/dev.sh package aarch64-apple-darwin x86_64-apple-darwin   # on macOS
./scripts/dev.sh package x86_64-pc-windows-msvc                     # on Windows
```

`package` writes `dist/io.gizlet.shelf-<version>-<target>-<tier>.gzl` with `bin/shelf` (or `bin/shelf.exe`), target PDFium in `lib/`, and the license notices. The shelf, article reader and subtitles use rayui to load Gizlet Sans from `GIZLET_FONT_DIR`. When the Runtime font pair is unavailable, rayui uses its embedded fallback fonts. Build runtime 1's raylib in a [gizlet/os](https://github.com/gizlet/os) checkout with `bazel build --config=r36s //runtime:raylib`. Install on a handheld with `gizlet install shelf.gzl`.

Try it on a computer with generated content:

```sh
python3 tools/make-samples.py                 # samples/library
mkdir -p save && ln -sfn "$PWD/samples/library" save/library
unset GIZLET_SHARED_DIR
./scripts/dev.sh run
```

| Variable | Effect |
| --- | --- |
| `GIZLET_SAVE_DIR` | The profile's save folder (`./save` by default) |
| `GIZLET_SHARED_DIR` | The launcher's device-wide content folder for this app's official catalogue |
| `GIZLET_LANG` | `zh-CN` for Chinese |
| `GIZLET_INPUT_CONFIG` | Path to a [gizlet/device-input](https://github.com/gizlet/device-input) JSON mapping file |
| `GIZLET_SWAP_AB` | `1` to swap controller A and B when no `GIZLET_INPUT_CONFIG` is loaded |
| `SHELF_CATALOG` | Override the catalogue URL instead of `https://pocketlibrary.cc/my-pocket-library/pocket-dir.json` (for example `http://127.0.0.1:8765/pocket-dir.json`). A `catalog=` entry in `settings.ini` also overrides the default |
| `SHELF_WINDOW` | The desktop window size, such as `1280x960`. On Gizlet OS the app takes the panel's size |
| `SHELF_SCRIPT`, `SHELF_CAPTURE` | Scripted presses (`A A Right Y wait:6 A*2.2`) and a PNG written when they end; `tools/screenshots.sh` uses them |
| `SHELF_PDFIUM`, `SHELF_GST_LIB`, `SHELF_MEDIA_BACKEND` | Override PDFium/GStreamer library paths or force `native` / `gst` playback backend |
| `SHELF_PROFILE_FRAMES` | Render `N` hidden frames and print Mali-G31 draw/vertex/FBO diagnostics |
| `GIZLET_POWER_SOCKET` | Another power service socket, for tests |

`cargo run --no-default-features --example probe -- FILE` checks PDF rendering or playback without the UI, also on a handheld through `gizlet-run`.

## Downloads and profile data

Profiles on a device share the official catalogue and downloads through `GIZLET_SHARED_DIR`. On first use, the app moves an existing official library into that folder and fills gaps in an existing shared collection. If the launcher omits `GIZLET_SHARED_DIR` or the effective URL is a custom one, content stays under `GIZLET_SAVE_DIR`. `SHELF_CATALOG` takes precedence over `catalog=` in the profile's settings.

On Gizlet OS with the system download service, shared downloads can continue after you leave the app. Reopening the shelf picks up completed episodes and ongoing downloads. On other systems downloads run inside the app.

| Folder | File | Holds |
| --- | --- | --- |
| Content | `library/` | Synced online catalogue (`.pocket-dir.json`, covers) and downloaded episodes |
| Content | `library.jsonl` | Rebuildable index with the content IDs of each item's files. Missing items stay marked `missing` |
| Content | `cache/covers/`, `cache/fonts/` | Regenerable cover and font caches |
| Profile | `settings.ini` | Screen-off delay, bedtime timer, and optional `catalog=` override |
| Profile | `progress.jsonl` | Reading events (`open`, `pos` every 10 s, `done`), compacted into `snap` lines past 512 KiB |
| Profile | `state.json` | Progress per item, written at start and exit |

## Key files

| Path | What |
| --- | --- |
| `src/library.rs` | The folder format: items, page audio names, `book.json` |
| `src/index.rs`, `src/id.rs` | The library index, quick and full scans, content IDs, missing and offline items |
| `src/progress.rs` | The progress log and its records |
| `src/gst.rs`, `src/media_macos.m`, `src/media_windows.cpp`, `src/pdf.rs` | Media playback (GStreamer on Gizlet OS/Linux, native AVFoundation on macOS, native Media Foundation on Windows) and PDFium |
| `src/online.rs` | Online catalogue sync and verified downloads (thin wrapper over [`idy/my-pocket-core`](https://github.com/idy/my-pocket-core), which also provides `power`, `volume`, `natural`, and `images`) |
| `src/ui/` | Responsive screens with batched ShapeAtlas/SDF rendering, browsing, reading along, playback, locking and settings |
| `tools/` | [Library rebuilder](tools/README.md), checker and converter, sample library, screenshots |
| `skill/shelf-library/` | [Agent instructions](skill/shelf-library/SKILL.md) for organizing and converting a local library |
| `examples/art.rs` | Draws `store/icon.png`, `store/cover.png`, and `store/pattern.png` |

## License

MIT, see [LICENSE](LICENSE). Code adapted from Emulation Center and Overeaten, the fonts and PDFium carry their own notices: see [NOTICE.md](NOTICE.md) and [ASSETS.md](ASSETS.md).
