# My Pocket Library: notices

My Pocket Library is free software under the MIT License (`LICENSE`, shipped as
`licenses/shelf-MIT.txt`). Its source is at https://github.com/idy/my-pocket-library.

My Pocket Library contains no books, audio or video. Media is downloaded on demand
from the online catalogue into the app's save folder.

## Code from other projects

| Files | From | License |
| --- | --- | --- |
| `src/ui/canvas.rs`, `src/ui/text.rs` | [Emulation Center](https://github.com/gizlet/emulation-center) and [rayui](https://github.com/gizlet/rayui), Copyright (c) 2026 gizlet | MIT |
| Shared catalogue, power, volume, natural sort and image modules | [my-pocket-core](https://github.com/idy/my-pocket-core), Copyright (c) 2026 idy | MIT |
| `scripts/package.sh`, `scripts/pack.py`, `scripts/zig-cc`, `.cargo/config.toml`, `scripts/msvc-static-crt.cmake` | [Overeaten](https://github.com/gizlet/overeaten) and [Models Viewer](https://github.com/gizlet/models-viewer), Copyright (c) 2026 gizlet | MIT |
| UI font atlases (`licenses/rayui-MIT.txt`) | [rayui](https://github.com/gizlet/rayui), Copyright (c) 2026 gizlet | MIT |
| Controls mapping and evdev reader (`licenses/gizlet-device-input-MIT.txt`) | [gizlet-device-input](https://github.com/gizlet/device-input), Copyright (c) 2026 gizlet | MIT |

The MIT License of those projects:

> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## Fonts

The UI loads Gizlet Sans from the selected Gizlet Runtime. Rayui embeds the following fallback fonts in the executable.

| Font | License | File |
| --- | --- | --- |
| Inter | SIL Open Font License 1.1 | `licenses/Inter-OFL.txt` |
| Space Grotesk | SIL Open Font License 1.1 | `licenses/SpaceGrotesk-OFL.txt` |
| Droid Sans Fallback | Apache License 2.0 | `licenses/DroidSansFallback-LICENSE.txt` |

## PDFium

Each package carries its platform's PDFium shared library (`lib/libpdfium.so` on
Gizlet OS, `lib/libpdfium.dylib` on macOS, `lib/pdfium.dll` on Windows) as built
by [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) (release
`chromium/8193`), unmodified. PDFium is under the BSD-3-Clause and Apache 2.0
licenses; it and the libraries built into it carry the notices in
`licenses/pdfium/`.

## Runtime

On Gizlet OS, the UI links raylib 6.0 (zlib license) and playback loads
GStreamer and FFmpeg (LGPL) from Gizlet runtime 1, which is part of Gizlet OS
and not included in the `lite` package. Desktop `full` packages statically link
raylib 6.0 (zlib license) and use the host OS's native AVFoundation (macOS) or
Media Foundation (Windows) APIs.
