#!/usr/bin/env python3
"""Checks a library for My Pocket Library folder before it goes on the card.

    python3 tools/check-library.py LIBRARY [--strict]

Lists every item the way My Pocket Library will read it (book, album or video set, with
its pages and the audio bound to them) and reports problems: audio for pages
a book lacks, extra PDFs, unreadable book.json, loose files, unsupported
files. With ffprobe on PATH it also checks codecs and video sizes. Exits 1
on errors, and with --strict on warnings too. The rules are the ones in
docs/library-format.md and src/library.rs.
"""

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

AUDIO = {"mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav"}
VIDEO = {"mp4", "m4v", "mkv", "webm", "mov"}
IMAGE = {"jpg", "jpeg", "png"}
AUDIO_CODECS = {"mp3", "mp2", "aac", "alac", "vorbis", "opus", "flac"}
VIDEO_CODECS = {"h264", "hevc", "vp8", "vp9", "mpeg4", "mpeg2video"}
TRACK = re.compile(r"^[pP](\d{1,4})(?:-(\d+))?(?:[ _](.*))?$")
HIDDEN = {"System Volume Information", "lost+found", "$RECYCLE.BIN"}


def natural(name):
    return [(0, int(part), "") if part.isdigit() else (1, 0, part.lower()) for part in re.split(r"(\d+)", name) if part]


def ext(name):
    return name.rsplit(".", 1)[1].lower() if "." in name.strip(".") else ""


def stem(name):
    return name.rsplit(".", 1)[0] if "." in name else name


def pdf_pages(path):
    data = path.read_bytes()
    counts = [int(n) for n in re.findall(rb"/Type\s*/Pages\b[^>]*?/Count\s+(\d+)", data)]
    counts += [int(n) for n in re.findall(rb"/Count\s+(\d+)[^>]*?/Type\s*/Pages\b", data)]
    return max(counts) if counts else len(re.findall(rb"/Type\s*/Page\b", data)) or None


def probe(path):
    if not shutil.which("ffprobe"):
        return None
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height", "-of", "json", str(path)],
        capture_output=True,
        text=True,
    )
    try:
        return json.loads(out.stdout).get("streams", [])
    except json.JSONDecodeError:
        return []


class Report:
    def __init__(self):
        self.errors = 0
        self.warnings = 0

    def error(self, where, message):
        self.errors += 1
        print(f"  ERROR {where}: {message}")

    def warn(self, where, message):
        self.warnings += 1
        print(f"  warn  {where}: {message}")


def check_item(root, folder, files, report):
    rel = folder.relative_to(root).as_posix()
    names = sorted((f for f in files if not f.startswith(".")), key=natural)
    pdfs = [n for n in names if ext(n) == "pdf"]
    pages = [n for n in names if ext(n) in IMAGE and stem(n).isdigit()]
    covers = [n for n in names if ext(n) in IMAGE and stem(n).lower() == "cover"]
    audio = [n for n in names if ext(n) in AUDIO]
    videos = [n for n in names if ext(n) in VIDEO]

    def text_file(want):
        found = [f for f in files if (f[1:] if f.startswith(".") else f).lower() == want]
        return sorted(found, key=lambda f: f.startswith("."))[0] if found else None

    subtitles, article = text_file("subtitles.srt"), text_file("article.txt")
    known = set(pdfs + pages + covers + audio + videos + ["book.json", subtitles, article])
    for n in names:
        if n not in known:
            report.warn(f"{rel}/{n}", "not a file My Pocket Library reads; ignored")

    material = None
    if ".material.json" in files:
        try:
            material = json.loads((folder / ".material.json").read_text(encoding="utf-8")).get("kind")
        except (json.JSONDecodeError, UnicodeDecodeError, AttributeError) as e:
            report.warn(f"{rel}/.material.json", f"unreadable: {e}")

    meta = {}
    if "book.json" in names:
        try:
            meta = json.loads((folder / "book.json").read_text(encoding="utf-8"))
            unknown = set(meta) - {"title", "series", "level", "kind", "auto_turn"}
            if unknown:
                report.warn(f"{rel}/book.json", f"unknown fields {sorted(unknown)}")
            if meta.get("kind") not in (None, "picture", "textbook"):
                report.error(f"{rel}/book.json", "kind must be picture or textbook")
        except (json.JSONDecodeError, UnicodeDecodeError) as e:
            report.error(f"{rel}/book.json", f"unreadable: {e}")

    count = None
    if pdfs:
        kind = "book"
        if len(pdfs) > 1:
            report.warn(rel, f"more than one PDF; only {pdfs[0]} is used")
        if pages:
            report.warn(rel, "both a PDF and page images; the images are ignored")
        count = pdf_pages(folder / pdfs[0])
        if count is None:
            report.warn(f"{rel}/{pdfs[0]}", "could not count its pages")
    elif pages:
        kind = "book"
        count = len(pages)
    elif videos:
        kind = "video set"
    else:
        kind = "album"
    if kind == "book" and videos:
        report.warn(rel, "videos in a book folder are ignored")

    bound = {}
    plain = []
    for n in audio:
        m = TRACK.match(stem(n))
        if m and int(m.group(1)) > 0:
            page, part = int(m.group(1)), int(m.group(2) or 0)
            bound.setdefault(page, []).append(part)
            if kind != "book":
                report.warn(f"{rel}/{n}", "names a page, but the folder has no PDF or page images")
            elif count and page > count:
                report.error(f"{rel}/{n}", f"is for page {page}, but the book has {count}")
        else:
            if re.match(r"^[pP]\d", stem(n)):
                report.warn(f"{rel}/{n}", "looks like a page track but does not match pNNN, pNNN-K or 'pNNN Title'")
            plain.append(n)
    for page, parts in bound.items():
        if len(parts) != len(set(parts)):
            report.error(rel, f"page {page} has two tracks with the same part number")

    auto = meta.get("auto_turn")
    if auto is None and kind == "book" and audio:
        if meta.get("kind") == "textbook":
            auto = False
        elif meta.get("kind") == "picture":
            auto = bool(bound)
        else:
            auto = not plain and all(len(p) == 1 for p in bound.values())
    summary = {
        "book": f"book, {count if count else '?'} pages, {len(bound)} pages with audio, {len(plain)} plain tracks"
        + (", turns pages with the audio" if auto else ""),
        "album": f"album, {len(audio)} tracks",
        "video set": f"video set, {len(videos)} videos",
    }[kind]
    prose = material is not None and material not in ("picture-book", "textbook")
    if kind != "video set" and (subtitles or (article and prose)):
        summary += ", reads as captions" if subtitles else ", reads as text"
    if subtitles:
        text = (folder / subtitles).read_text(encoding="utf-8", errors="replace")
        if "-->" not in text:
            report.warn(f"{rel}/{subtitles}", "has no timed lines")
    print(f"{rel}: {summary}")

    for n in audio + videos:
        streams = probe(folder / n)
        if streams is None:
            break
        kinds = {s.get("codec_type"): s for s in streams}
        a, v = kinds.get("audio"), kinds.get("video")
        if a and a.get("codec_name") not in AUDIO_CODECS and not str(a.get("codec_name", "")).startswith("pcm_"):
            report.error(f"{rel}/{n}", f"audio codec {a.get('codec_name')} is not supported")
        if n in videos:
            if not v or v.get("codec_name") not in VIDEO_CODECS:
                report.error(f"{rel}/{n}", f"video codec {v.get('codec_name') if v else 'none'} is not supported")
            elif (v.get("width") or 0) > 1280 or (v.get("height") or 0) > 720:
                report.warn(f"{rel}/{n}", f"{v.get('width')}x{v.get('height')} is too large to play smoothly; convert to 480p")
            elif (v.get("height") or 0) > 480:
                report.warn(f"{rel}/{n}", f"{v.get('width')}x{v.get('height')} may stutter; 480p plays best")


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        sys.exit(__doc__)
    root = Path(args[0]).resolve()
    if not root.is_dir():
        sys.exit(f"{root} is not a folder")
    report = Report()
    items = 0

    def walk(folder, depth):
        nonlocal items
        entries = [e for e in folder.iterdir() if not e.name.startswith(".") and e.name not in HIDDEN]
        files = [e.name for e in folder.iterdir() if e.is_file() and e.name not in HIDDEN]
        media = [
            f
            for f in files
            if not f.startswith(".") and (ext(f) in AUDIO | VIDEO | {"pdf"} or (ext(f) in IMAGE and stem(f).isdigit()))
        ]
        if folder != root and media:
            items += 1
            check_item(root, folder, files, report)
            for e in entries:
                if e.is_dir():
                    report.warn(f"{e.relative_to(root).as_posix()}", "folder inside an item is not read")
            return
        if folder == root:
            for f in media:
                report.warn(f, "files directly in the library folder are not read; put them in a folder")
        for e in sorted((e for e in entries if e.is_dir()), key=lambda e: natural(e.name)):
            if depth < 12:
                walk(e, depth + 1)

    walk(root, 0)
    print(f"\n{items} items, {report.errors} errors, {report.warnings} warnings")
    strict = "--strict" in sys.argv
    sys.exit(1 if report.errors or (strict and report.warnings) else 0)


if __name__ == "__main__":
    main()
