# My Pocket Library

A Gizlet app for children to read along with timed subtitles and listen offline. It syncs its library from `https://pocketlibrary.cc/my-pocket-library/pocket-dir.json` into `library/` under the selected content folder. Setup and controls are in [README.md](README.md).

## Commands

Run these from the repository root. `./scripts/dev.sh test` must pass before each commit. Also run `./scripts/dev.sh package` after changing the build, packaging, assets, or `gizlet.toml`.

| Command | Does |
| --- | --- |
| `./scripts/dev.sh run` | Opens the desktop window, fetching PDFium first |
| `./scripts/dev.sh build` | Builds the desktop executable |
| `./scripts/dev.sh test` | Runs the unit tests without raylib, then builds the UI |
| `./scripts/dev.sh package` | Writes the `.gzl` packages declared in `gizlet.toml` to `dist/` |

`python3 tools/check-library.py samples/library` checks the library rules against the generated samples. `python3 -m unittest discover -s tools` tests rebuilding messy folders against the checker. Keep both tools in step with `src/library.rs`. `tools/screenshots.sh` recaptures `store/screenshots`.

## Gizlet rules

- `gizlet.toml` describes the app for the Store and devices, as the [format specification](https://github.com/gizlet/gizlet/blob/main/docs/gizlet-toml.md) defines. Keep `id`, the package targets, and the save layout compatible with released versions.
- Every push to `main` publishes `<version>-dev.<run number>` to the Store's dev channel. To publish a stable release, push the tag `v<version>` on a commit in `main`, then raise `version` in a pull request. Keep `version` free of `-` and `+` suffixes.
- Design for Gizlet handhelds and desktops: lay the UI out responsively from a 640×480 minimum logical viewport (exact 4:3 on the 640×480 R36S and 1024×768 R36MAX2, expanding edge-to-edge without letterboxing on wider or taller desktop windows). On Gizlet OS the window opens at the panel's own size. Stay within Mali-G31's 60 FPS budget (ShapeAtlas batching, SDF rings/outlines, cached carousel FBOs, 24×4096 KMS batch, zero per-frame CPU rasterization). Every screen usable with the D-pad, A, and B, and keyboard equivalents on desktop. Controls follow `gizlet-device-input` (`GIZLET_INPUT_CONFIG` and `GIZLET_SWAP_AB`).
- Keep `progress.jsonl`, `state.json` and `settings.ini` under `GIZLET_SAVE_DIR`. Resolve `Library::open` once at startup. Use its `base` for `library.jsonl`, `cache/covers/` and `cache/fonts/`, and its `root` for `library/`. Only the official URL can use `GIZLET_SHARED_DIR`. Custom catalogues and launchers without a shared directory use the save folder. Choose localized text from `GIZLET_LANG`.
- Ship only code and assets the project may redistribute. Record each third-party asset in `ASSETS.md` and keep the license notices of copied code.
- Keep `README.md` and this file current when commands, controls, structure, or rules change.

## Project rules

- Downloading, catalogue syncing, power, volume, natural sort and image decoding are shared with My Pocket Vocabulary through `idy/my-pocket-core`. Bind `Downloads::start_for_root` to the selected library so the system queue follows the same source as the shelf. Keep the startup scan and the asynchronous `settled` and `finished` refreshes for work completed outside the app. Catalogue sync preserves installed media. Publish only content the project has rights to distribute. Keep the demo made from personal media on localhost.
- Keep the save files compatible: `progress.jsonl` is append-only and never drops a record; `library.jsonl` can always be rebuilt. Item IDs are content IDs (`src/id.rs`); changing how they are computed loses every profile's progress.
- The library format is documented in `docs/library-format.md` and `docs/library-format.zh-CN.md`; change both with `src/library.rs` and `tools/check-library.py`.
- Load GStreamer (Linux / Gizlet OS) and PDFium at run time; do not link them. Desktop packages use native AVFoundation (macOS) and Media Foundation (Windows) so they run without external dependencies, with Windows statically linking the MSVC CRT.

Started with [gizlet/skill](https://github.com/gizlet/skill) at cc8d1f6. Use its migration guide to adopt newer conventions.
