#!/usr/bin/env python3
"""Converts a library's audio and video for the handheld with ffmpeg,
copying the folder tree to a new place.

    python3 tools/normalize.py SOURCE DEST [--audio-format mp3|m4a] [--jobs N]

- Audio is loudness-normalized to -16 LUFS (EBU R128), so every track plays
  at the same volume, and written as MP3 (128 kb/s) or AAC in .m4a.
- Video becomes H.264 (Main profile) of at most 854×480 at 30 fps or less,
  with AAC audio normalized the same way, in MP4 with faststart.
- PDFs, pictures and book.json are copied as they are. Files already in DEST
  are skipped, so a stopped run can resume.
"""

import argparse
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

AUDIO = {".mp3", ".m4a", ".aac", ".ogg", ".oga", ".opus", ".flac", ".wav", ".wma", ".ape"}
VIDEO = {".mp4", ".m4v", ".mkv", ".webm", ".mov", ".avi", ".flv", ".wmv", ".rmvb", ".ts"}
COPY = {".pdf", ".jpg", ".jpeg", ".png", ".json"}
LOUDNORM = "loudnorm=I=-16:TP=-1.5:LRA=11"


def plan(src, dest, audio_format):
    for path in sorted(src.rglob("*")):
        if not path.is_file() or any(part.startswith(".") for part in path.relative_to(src).parts):
            continue
        rel = path.relative_to(src)
        suffix = path.suffix.lower()
        if suffix in AUDIO:
            yield path, dest / rel.with_suffix("." + audio_format), "audio"
        elif suffix in VIDEO:
            yield path, dest / rel.with_suffix(".mp4"), "video"
        elif suffix in COPY:
            yield path, dest / rel, "copy"


def convert(job, audio_format):
    src, out, kind = job
    if out.exists():
        return f"skip  {out}"
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_name(out.stem + ".part" + out.suffix)
    if kind == "copy":
        shutil.copyfile(src, out)
        return f"copy  {out}"
    if kind == "audio":
        codec = ["-c:a", "libmp3lame", "-b:a", "128k"] if audio_format == "mp3" else ["-c:a", "aac", "-b:a", "128k"]
        args = ["-vn", "-af", LOUDNORM, "-ar", "44100", *codec]
    else:
        args = [
            "-vf", "scale='min(854,iw)':'min(480,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2,fps='min(30,source_fps)'",
            "-c:v", "libx264", "-profile:v", "main", "-preset", "medium", "-crf", "23", "-pix_fmt", "yuv420p",
            "-af", LOUDNORM, "-c:a", "aac", "-b:a", "128k", "-ar", "44100",
            "-movflags", "+faststart", "-sn", "-dn",
        ]
    cmd = ["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-i", str(src), "-map_metadata", "-1", *args, str(tmp)]
    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode != 0:
        tmp.unlink(missing_ok=True)
        return f"FAIL  {src}: {result.stderr.strip()[-300:]}"
    tmp.rename(out)
    return f"{kind:5} {out}"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--audio-format", choices=["mp3", "m4a"], default="mp3")
    parser.add_argument("--jobs", type=int, default=2)
    args = parser.parse_args()
    if not shutil.which("ffmpeg"):
        sys.exit("ffmpeg is not on PATH")
    src, dest = args.source.resolve(), args.dest.resolve()
    if dest == src or src in dest.parents:
        sys.exit("DEST must be outside SOURCE")
    jobs = list(plan(src, dest, args.audio_format))
    failed = 0
    with ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        for line in pool.map(lambda j: convert(j, args.audio_format), jobs):
            print(line, flush=True)
            failed += line.startswith("FAIL")
    print(f"{len(jobs)} files, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
