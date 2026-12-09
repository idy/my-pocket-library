#!/usr/bin/env python3
"""Builds a small sample library from generated content only: PDFs drawn
here, illustrated PNG covers drawn in pure Python, and tones and test patterns
from ffmpeg. It shows every layout My Pocket Library reads (picture books,
textbooks, timed subtitle read-along, audio albums, and videos) and is what
the screenshots and checks use.

    python3 tools/make-samples.py [DEST]   (samples/library by default)
"""

import math
import shutil
import struct
import subprocess
import sys
import zlib
from pathlib import Path

COLORS = [(0.36, 0.55, 0.94), (0.94, 0.48, 0.36), (0.31, 0.75, 0.56), (0.78, 0.49, 0.86), (0.91, 0.70, 0.23)]


def write_png(path, width, height, rgba_rows):
    """Writes an RGBA PNG using only the Python standard library."""
    raw = bytearray()
    for row in rgba_rows:
        raw.append(0)
        raw.extend(row)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")
    path.write_bytes(data)


def cover_stripes(path, width, height, top_rgb, bot_rgb, shapes):
    """Draws a clean geometric children's cover PNG with gradient and shapes."""
    rows = []
    for y in range(height):
        ty = y / max(height - 1, 1)
        br = top_rgb[0] + (bot_rgb[0] - top_rgb[0]) * ty
        bg = top_rgb[1] + (bot_rgb[1] - top_rgb[1]) * ty
        bb = top_rgb[2] + (bot_rgb[2] - top_rgb[2]) * ty
        row = bytearray(width * 4)
        for x in range(width):
            r, g, b = br, bg, bb
            for kind, params, col in shapes:
                if kind == "circle":
                    cx, cy, rad = params
                    d = math.hypot(x - cx, y - cy) - rad
                    if d < 1.0:
                        a = max(0.0, min(1.0, 0.5 - d))
                        r = r * (1 - a) + col[0] * a
                        g = g * (1 - a) + col[1] * a
                        b = b * (1 - a) + col[2] * a
                elif kind == "rect":
                    rx, ry, rw, rh = params
                    if rx <= x <= rx + rw and ry <= y <= ry + rh:
                        r, g, b = col
                elif kind == "wave":
                    base_y, amp, freq = params
                    wy = base_y + math.sin(x * freq) * amp
                    if y >= wy:
                        r, g, b = col
            i = x * 4
            row[i] = int(max(0, min(255, round(r))))
            row[i + 1] = int(max(0, min(255, round(g))))
            row[i + 2] = int(max(0, min(255, round(b))))
            row[i + 3] = 255
        rows.append(row)
    write_png(path, width, height, rows)


def pdf(path, pages, title):
    """A landscape picture-book PDF: a sky, a sun, hills and big words."""
    objs = ["<< /Type /Catalog /Pages 2 0 R >>"]
    kids = " ".join(f"{3 + i * 2} 0 R" for i in range(len(pages)))
    objs.append(f"<< /Type /Pages /Kids [{kids}] /Count {len(pages)} >>")
    font = 3 + len(pages) * 2
    for i, words in enumerate(pages):
        r, g, b = COLORS[i % len(COLORS)]
        ops = [
            f"{0.85 + r * 0.15:.2f} {0.9 + g * 0.1:.2f} 1 rg 0 0 842 595 re f",
            "1 0.82 0.25 rg 690 470 m 740 470 l 740 520 l 690 520 l f",
            f"{r:.2f} {g:.2f} {b:.2f} rg 0 0 m 842 0 l 842 160 l 600 230 l 300 170 l 0 220 l f",
            "0.15 0.15 0.2 rg",
            f"BT /F1 64 Tf 70 330 Td ({words}) Tj ET",
            f"BT /F1 20 Tf 70 280 Td ({title} - {i + 1}) Tj ET",
        ]
        stream = "\n".join(ops)
        objs.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 842 595] /Contents {4 + i * 2} 0 R "
            f"/Resources << /Font << /F1 {font} 0 R >> >> >>"
        )
        objs.append(f"<< /Length {len(stream)} >>\nstream\n{stream}\nendstream")
    objs.append("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>")
    out = bytearray(b"%PDF-1.4\n")
    offsets = []
    for n, o in enumerate(objs, 1):
        offsets.append(len(out))
        out += f"{n} 0 obj\n{o}\nendobj\n".encode()
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    for off in offsets:
        out += f"{off:010d} 00000 n \n".encode()
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    path.write_bytes(out)


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", *args], check=True)


def tone(path, freq, seconds=3):
    codec = {".mp3": ["-c:a", "libmp3lame"], ".m4a": ["-c:a", "aac"], ".ogg": ["-c:a", "libopus"]}[path.suffix]
    ffmpeg("-f", "lavfi", "-i", f"sine=frequency={freq}:duration={seconds}", *codec, str(path))


def picture(path, color, size="1200x900"):
    ffmpeg("-f", "lavfi", "-i", f"color=c={color}:s={size}:d=1", "-frames:v", "1", str(path))


def main():
    dest = Path(sys.argv[1] if len(sys.argv) > 1 else "samples/library")
    if dest.exists():
        shutil.rmtree(dest)

    book = dest / "Picture books" / "Level A" / "The Sun and the Hill"
    book.mkdir(parents=True)
    pdf(book / "book.pdf", ["The sun", "is up.", "The hill", "is green.", "Good night!"], "The Sun and the Hill")
    for i in range(5):
        tone(book / f"p{i + 1:03}.mp3", 330 + i * 60)

    book2 = dest / "Picture books" / "Level A" / "Red, Blue, Yellow"
    book2.mkdir(parents=True)
    for i, color in enumerate(["0xef7b5b", "0x5b8def", "0xe8b23a"]):
        picture(book2 / f"{i + 1:03}.jpg", color)
    cover_stripes(
        book2 / "cover.png",
        480,
        640,
        (248, 244, 236),
        (232, 224, 212),
        [
            ("circle", (150, 210, 105), (239, 123, 91)),
            ("circle", (325, 290, 115), (91, 141, 239)),
            ("circle", (220, 445, 95), (232, 178, 58)),
            ("rect", (44, 560, 392, 22), (48, 58, 76)),
        ],
    )
    for i in range(3):
        tone(book2 / f"p{i + 1:03}.m4a", 440 + i * 40)

    story = dest / "Stories" / "The Little Star"
    story.mkdir(parents=True)
    tone(story / "01 The Little Star.mp3", 392, 12)
    (story / "subtitles.srt").write_text(
        "1\n00:00:00,000 --> 00:00:03,000\nHigh above the quiet hills, a little star woke up.\n\n"
        "2\n00:00:03,000 --> 00:00:06,000\nIt blinked once, twice, and painted the clouds with silver light.\n\n"
        "3\n00:00:06,000 --> 00:00:09,000\nDown below, a sleepy fox looked up and smiled at the sky.\n\n"
        "4\n00:00:09,000 --> 00:00:12,000\nGood night, little star. See you again tomorrow!\n",
        encoding="utf-8",
    )
    (story / ".material.json").write_text(
        '{"version":1,"kind":"story","tags":["bedtime","english"],"difficulty":{"level":"A1"}}\n',
        encoding="utf-8",
    )
    cover_stripes(
        story / "cover.png",
        480,
        640,
        (28, 44, 88),
        (56, 86, 152),
        [
            ("circle", (240, 220, 92), (255, 212, 92)),
            ("circle", (284, 198, 76), (36, 56, 108)),
            ("circle", (130, 140, 12), (255, 238, 170)),
            ("circle", (360, 130, 10), (255, 238, 170)),
            ("circle", (160, 320, 8), (255, 238, 170)),
            ("wave", (470, 24, 0.014), (30, 50, 96)),
            ("wave", (525, 18, 0.019), (20, 34, 68)),
        ],
    )

    text = dest / "Textbooks" / "Sample English" / "Grade 3 Unit 1"
    text.mkdir(parents=True)
    pdf(text / "book.pdf", ["Unit 1", "Hello!", "Let's talk", "Let's chant"], "Grade 3 Unit 1")
    tone(text / "p002 Hello.mp3", 392)
    tone(text / "p003-1 Let's talk.mp3", 440)
    tone(text / "p003-2 Let's learn.mp3", 494)
    tone(text / "p004 Let's chant.mp3", 523)
    tone(text / "05 Unit review.mp3", 587)
    (text / "book.json").write_text('{"kind": "textbook", "series": "Sample English", "level": "Grade 3"}\n')

    songs = dest / "Songs" / "Morning songs"
    songs.mkdir(parents=True)
    for i, name in enumerate(["Good morning", "Wash your hands", "Breakfast time"]):
        tone(songs / f"{i + 1:02} {name}.mp3", 300 + i * 100, 4)
    cover_stripes(
        songs / "cover.png",
        480,
        480,
        (69, 181, 196),
        (42, 118, 148),
        [
            ("circle", (180, 290, 56), (255, 255, 255)),
            ("circle", (315, 255, 56), (255, 255, 255)),
            ("rect", (218, 120, 18, 170), (255, 255, 255)),
            ("rect", (353, 85, 18, 170), (255, 255, 255)),
            ("rect", (218, 92, 153, 28), (255, 212, 92)),
        ],
    )

    videos = dest / "Videos" / "Shapes and colors"
    videos.mkdir(parents=True)
    for i, source in enumerate(["testsrc", "smptebars"]):
        ffmpeg(
            "-f", "lavfi", "-i", f"{source}=size=854x480:rate=30:duration=6",
            "-f", "lavfi", "-i", "sine=frequency=262:duration=6",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", "-movflags", "+faststart",
            str(videos / f"Episode {i + 1}.mp4"),
        )
    print(dest)


if __name__ == "__main__":
    main()
