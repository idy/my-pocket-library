#!/usr/bin/env python3
"""Builds a small sample library from generated content only: PDFs drawn
here, tones and test patterns from ffmpeg. It shows every layout My Pocket Library reads
and is what the screenshots and checks use.

    python3 tools/make-samples.py [DEST]   (samples/library by default)
"""

import shutil
import subprocess
import sys
from pathlib import Path

COLORS = [(0.36, 0.55, 0.94), (0.94, 0.48, 0.36), (0.31, 0.75, 0.56), (0.78, 0.49, 0.86), (0.91, 0.70, 0.23)]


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
    picture(book2 / "cover.jpg", "0xc77ddb", "640x480")
    for i in range(3):
        tone(book2 / f"p{i + 1:03}.m4a", 440 + i * 40)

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
        tone(songs / f"{i + 1:02} {name}.ogg", 300 + i * 100, 4)
    picture(songs / "cover.png", "0x45b5c4", "480x480")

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
