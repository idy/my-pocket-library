#!/usr/bin/env python3
"""Rebuild a library for My Pocket Library from a folder of mixed media."""

import argparse
import json
import os
import re
import shutil
import sys
import tempfile
import unicodedata
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
from fnmatch import fnmatchcase
from pathlib import Path

from transcode import transcode

AUDIO = {".mp3", ".m4a", ".aac", ".ogg", ".oga", ".opus", ".flac", ".wav"}
VIDEO = {".mp4", ".m4v", ".mkv", ".webm", ".mov"}
IMAGE = {".jpg", ".jpeg", ".png"}
HIDDEN = {"System Volume Information", "lost+found", "$RECYCLE.BIN"}
MAX_DEPTH = 12
TRACK = re.compile(r"p([0-9]{1,4})(?:-[0-9]+)?(?:[ _].*)?", re.IGNORECASE)
MONTHS = "january february march april may june july august september october november december".split()
RESERVED = re.compile(r"^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)", re.IGNORECASE)


def portable(name):
    name = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", unicodedata.normalize("NFC", name))
    name = name.strip(" .")
    if not name or name in HIDDEN or RESERVED.match(name):
        name = "_" + name
    return name.encode("utf-8")[:220].decode("utf-8", errors="ignore").rstrip(" .")


def path_key(name):
    return unicodedata.normalize("NFC", name).casefold()


def free_name(name, occupied, extension=""):
    name = portable(name)
    candidate = name + extension
    index = 2
    while path_key(candidate) in occupied:
        candidate = f"{name} ({index}){extension}"
        index += 1
    occupied.add(path_key(candidate))
    return candidate


def is_page(path):
    return path.suffix.lower() in IMAGE and path.stem.isascii() and path.stem.isdigit()


def is_cover(path):
    return path.suffix.lower() in IMAGE and path.stem.casefold() == "cover"


def page_track(path):
    match = TRACK.fullmatch(path.stem)
    return bool(match and int(match[1]))


def media_kind(path):
    suffix = path.suffix.lower()
    if suffix == ".pdf" or is_page(path):
        return "book"
    if suffix in AUDIO:
        return "album"
    if suffix in VIDEO:
        return "video"
    return None


def scan(source, patterns, hint_path):
    def raise_error(error):
        raise error

    folders = {}
    skipped = {}
    for directory, dirs, names in os.walk(source, onerror=raise_error):
        folder = Path(directory).relative_to(source)
        dirs[:] = sorted(
            name for name in dirs
            if not name.startswith(".") and name not in HIDDEN and not (source / folder / name).is_symlink()
        )
        for name in sorted(names):
            path = folder / name
            if name.startswith(".") or name in HIDDEN or source / path == hint_path:
                continue
            if (source / path).is_symlink() or not (source / path).is_file():
                skipped[path.as_posix()] = "not a regular file"
            elif any(fnmatchcase(path.as_posix(), pattern) for pattern in patterns):
                skipped[path.as_posix()] = "ignored by hint"
            else:
                folders.setdefault(folder, []).append(path)
    return folders, skipped


@dataclass
class Item:
    directory: Path
    kind: str
    files: dict = field(default_factory=dict)
    metadata: dict = field(default_factory=dict)
    occupied: set = field(default_factory=set)

    def add(self, path, name=None, bind_pages=False):
        stem = name or path.stem
        if path.suffix.lower() in AUDIO and page_track(path) and not bind_pages:
            stem = "Track " + stem
        self.files[free_name(stem, self.occupied, path.suffix.lower())] = path


class Layout:
    def __init__(self):
        self.items = []
        self.groups = {Path(): Path()}
        self.occupied = defaultdict(set)

    def group(self, folder):
        if len(folder.parts) >= MAX_DEPTH:
            folder = Path(*folder.parts[:MAX_DEPTH - 1])
        if folder not in self.groups:
            parent = self.group(folder.parent)
            self.groups[folder] = parent / free_name(folder.name, self.occupied[parent])
        return self.groups[folder]

    def item(self, folder, name, kind):
        parent = self.group(folder)
        item = Item(parent / free_name(name, self.occupied[parent]), kind)
        self.items.append(item)
        return item


def relative(value):
    if not isinstance(value, str) or "\\" in value:
        raise ValueError(f"expected a relative, slash-separated path: {value!r}")
    path = Path(value)
    if not path.parts or path.is_absolute() or ".." in path.parts:
        raise ValueError(f"expected a relative path: {value!r}")
    return path


def metadata(value):
    if not isinstance(value, dict):
        raise ValueError("book metadata must be an object")
    for key, entry in value.items():
        if key in {"title", "series", "level", "kind"} and isinstance(entry, str):
            if key != "kind" or entry in {"picture", "textbook"}:
                continue
        if key == "auto_turn" and isinstance(entry, bool):
            continue
        raise ValueError(f"invalid book metadata field {key!r}")
    return value


def load_hints(path):
    data = json.loads(path.read_text(encoding="utf-8")) if path else {}
    if not isinstance(data, dict) or data.keys() - {"ignore", "items", "rename"}:
        raise ValueError("hints must be an object with optional ignore, items and rename lists")
    patterns = data.get("ignore", [])
    items = data.get("items", [])
    renames = data.get("rename", [])
    if not isinstance(patterns, list) or not all(isinstance(pattern, str) for pattern in patterns):
        raise ValueError("hint ignore must be a list of glob patterns")
    if not isinstance(items, list):
        raise ValueError("hint items must be a list")
    if not isinstance(renames, list):
        raise ValueError("hint rename must be a list")
    rules = []
    for rule in renames:
        if not isinstance(rule, dict) or rule.keys() != {"pattern", "replacement"} or not all(
            isinstance(value, str) for value in rule.values()
        ):
            raise ValueError("each rename rule needs a pattern and a replacement")
        rules.append((re.compile(rule["pattern"]), rule["replacement"]))
    return patterns, items, rules


def rename_paths(paths, rules):
    renamed = {}
    occupied = set()
    for path in paths:
        name = path.as_posix()
        for pattern, replacement in rules:
            name = pattern.sub(replacement, name)
        directory = relative(name)
        if len(directory.parts) > MAX_DEPTH or any(portable(part) != part for part in directory.parts):
            raise ValueError(f"invalid renamed My Pocket Library item path: {directory}")
        key = tuple(map(path_key, directory.parts))
        if key in occupied:
            raise ValueError(f"rename rules produced a duplicate item: {directory}")
        occupied.add(key)
        renamed[path] = directory
    for directory in renamed.values():
        if any(tuple(map(path_key, parent.parts)) in occupied for parent in directory.parents):
            raise ValueError(f"rename rules nested an item inside another item: {directory}")
    return renamed


def add_hints(layout, hints, available):
    used = set()
    for hint in hints:
        if not isinstance(hint, dict) or hint.keys() - {"path", "files", "metadata"}:
            raise ValueError("each item hint needs path and files, and optionally metadata")
        directory = relative(hint.get("path"))
        if len(directory.parts) > MAX_DEPTH or any(portable(part) != part for part in directory.parts):
            raise ValueError(f"invalid My Pocket Library item path: {directory}")
        files = hint.get("files")
        if not isinstance(files, dict) or not files:
            raise ValueError(f"{directory}: files must map output filenames to source paths")
        destinations = {}
        occupied = set()
        kinds = Counter()
        for name, value in files.items():
            origin = relative(value)
            destination = Path(name)
            if portable(name) != name or path_key(name) in occupied:
                raise ValueError(f"{directory}: invalid or duplicate output filename: {name!r}")
            if origin not in available:
                raise ValueError(f"{directory}: unavailable source file: {origin}")
            kind = media_kind(destination)
            suffix = destination.suffix.lower()
            if suffix != origin.suffix.lower() or not (kind or is_cover(destination)):
                raise ValueError(f"{directory}: unsupported output name for {origin}: {name!r}")
            kinds["pdf" if suffix == ".pdf" else kind or "cover"] += 1
            if suffix in AUDIO and page_track(destination):
                kinds["page audio"] += 1
            destinations[name] = origin
            occupied.add(path_key(name))
        has_pages = kinds["pdf"] or kinds["book"]
        if (kinds["pdf"] > 1 or (kinds["pdf"] and kinds["book"])
                or (has_pages and kinds["video"]) or kinds["cover"] > 1
                or (kinds["video"] and kinds["album"])
                or (kinds["page audio"] and not has_pages)
                or not (has_pages or kinds["album"] or kinds["video"])):
            raise ValueError(f"{directory}: files do not form one My Pocket Library book, album or video set")
        kind = "book" if has_pages else "video" if kinds["video"] else "album"
        item = layout.item(directory.parent, directory.name, kind)
        if item.directory.as_posix() != directory.as_posix():
            raise ValueError(f"conflicting hint destination: {directory}")
        item.files = destinations
        item.metadata = metadata(hint.get("metadata", {}))
        used.update(destinations.values())
    return used


def title_key(name):
    name = unicodedata.normalize("NFKC", name).casefold()
    name = re.sub(r"^[0-9]{1,3}[ ._-]+", "", name)
    return "".join(character for character in name if character.isalnum())


def month_key(name):
    name = unicodedata.normalize("NFKC", name).casefold()
    match = re.fullmatch(r"0?([1-9]|1[0-2])\s*月", name)
    if match:
        return int(match[1])
    match = re.fullmatch(r"(?:.*\bbook\s+)?0?([1-9]|1[0-2])[\s_-]*([a-z]+)", name)
    if match:
        number, label = int(match[1]), match[2]
        month = MONTHS[number - 1]
        if label in {month, month[:3]} or (number == 10 and label == "otc"):
            return number
    return None


def nearby(folder):
    return [folder, *list(folder.parents)[:2]]


def pair_books(pdfs, audio_by_folder):
    titles = defaultdict(list)
    months = defaultdict(list)
    month_folders = defaultdict(list)
    for folder, tracks in audio_by_folder.items():
        for scope in nearby(folder):
            for track in tracks:
                titles[scope, title_key(track.stem)].append((folder, (track,)))
        for anchor in (folder, folder.parent):
            month = month_key(anchor.name)
            if month:
                month_folders[anchor, month].append(tuple(tracks))
                break
    for (anchor, month), groups in month_folders.items():
        if len(groups) == 1:
            for scope in nearby(anchor):
                months[scope, month].append((anchor, groups[0]))

    proposals = {}
    for pdf in pdfs:
        candidates = {}
        matches = ((titles, title_key(pdf.stem), 2), (months, month_key(pdf.stem), 3))
        for scopes, key, max_distance in matches:
            if not key:
                continue
            for distance, scope in enumerate(nearby(pdf.parent)):
                for folder, tracks in scopes.get((scope, key), []):
                    distance_sum = distance + len(folder.parts) - len(scope.parts)
                    if distance_sum <= max_distance:
                        candidates[tracks] = min(candidates.get(tracks, distance_sum), distance_sum)
        if candidates:
            closest = min(candidates.values())
            nearest = [tracks for tracks, distance in candidates.items() if distance == closest]
            if len(nearest) == 1:
                proposals[pdf] = nearest[0]
    claims = Counter(track for tracks in proposals.values() for track in tracks)
    return {pdf: tracks for pdf, tracks in proposals.items() if all(claims[track] == 1 for track in tracks)}


def book_name(pdf):
    return pdf.stem.removeprefix(pdf.parent.name + " ") or pdf.stem


@dataclass
class Media:
    pdfs: list = field(default_factory=list)
    pages: list = field(default_factory=list)
    tracks: list = field(default_factory=list)
    videos: list = field(default_factory=list)
    covers: list = field(default_factory=list)
    metadata: Path = None

    @classmethod
    def from_files(cls, files):
        media = cls()
        for path in files:
            suffix = path.suffix.lower()
            if suffix == ".pdf":
                media.pdfs.append(path)
            elif is_page(path):
                media.pages.append(path)
            elif suffix in AUDIO:
                media.tracks.append(path)
            elif suffix in VIDEO:
                media.videos.append(path)
            elif is_cover(path):
                media.covers.append(path)
            elif path.name == "book.json":
                media.metadata = path
        return media

    def is_single_book(self):
        return not self.videos and (
            len(self.pdfs) == 1 and not self.pages or not self.pdfs and bool(self.pages)
        )


def add_auto_items(layout, folders, skipped, source):
    by_folder = {folder: Media.from_files(files) for folder, files in folders.items()}
    audio_by_folder = {}
    pdfs_to_match = []
    for folder, media in by_folder.items():
        if not media.is_single_book() and media.tracks:
            audio_by_folder[folder] = media.tracks
        if not media.is_single_book() or not media.tracks:
            pdfs_to_match.extend(media.pdfs)
    pairs = pair_books(pdfs_to_match, audio_by_folder)
    paired_tracks = {track for tracks in pairs.values() for track in tracks}
    groups = {parent for folder, files in folders.items() if files for parent in folder.parents}

    for folder, media in by_folder.items():
        tracks = [path for path in audio_by_folder.get(folder, []) if path not in paired_tracks]
        labels = [("book", book_name(pdf), [pdf], pairs.get(pdf, ())) for pdf in media.pdfs]
        if media.pages:
            ordered = sorted(media.pages, key=lambda path: (int(path.stem), path.name.casefold(), path.name))
            labels.append(("book", "Pages", ordered, ()))
        if media.is_single_book():
            kind, name, pages, matched = labels[0]
            labels[0] = (kind, name, pages + media.tracks, matched)
        if tracks:
            labels.append(("album", "Audio", tracks, ()))
        if media.videos:
            labels.append(("video", "Video", media.videos, ()))

        used = set(media.tracks) & paired_tracks
        for kind, name, files, matched in labels:
            if folder.parts and len(labels) == 1 and folder not in groups:
                item = layout.item(folder.parent, folder.name, kind)
            else:
                item = layout.item(folder, name, kind)
            for index, path in enumerate(files, 1):
                name = f"{index:03}" if is_page(path) else "book" if path.suffix.lower() == ".pdf" else None
                item.add(path, name=name, bind_pages=kind == "book")
            for path in matched:
                item.add(path)
            used.update(files)
            if media.covers:
                item.add(media.covers[0], name="cover")
                used.add(media.covers[0])
            if media.metadata and len(labels) == 1:
                try:
                    item.metadata = metadata(json.loads((source / media.metadata).read_text(encoding="utf-8")))
                    used.add(media.metadata)
                except ValueError as error:
                    skipped[media.metadata.as_posix()] = f"invalid metadata: {error}"
        for path in folders[folder]:
            if path not in used:
                skipped.setdefault(path.as_posix(), "no My Pocket Library item uses this file")
    return pairs


def write_json(path, data):
    with path.open("x", encoding="utf-8") as target:
        json.dump(data, target, ensure_ascii=False, indent=2)
        target.write("\n")


def media_outputs(items, copy_media):
    if copy_media:
        return
    for item in items:
        normalized = {}
        occupied = {
            path_key(name) for name in item.files
            if Path(name).suffix.lower() not in AUDIO | VIDEO
        }
        for name, origin in item.files.items():
            path = Path(name)
            suffix = path.suffix.lower()
            if suffix in AUDIO:
                name = free_name(path.stem, occupied, ".mp3")
            elif suffix in VIDEO:
                name = free_name(path.stem, occupied, ".mp4")
            normalized[name] = origin
        item.files = normalized


def materialize(source, stage, items, args):
    tasks = []
    for item in items:
        directory = stage / item.directory
        directory.mkdir(parents=True, exist_ok=True)
        for name, path in item.files.items():
            output = directory / name
            if output.exists():
                continue
            kind = media_kind(output)
            if not args.copy_media and kind in {"album", "video"}:
                tasks.append((source / path, output, "audio" if kind == "album" else "video"))
            else:
                with tempfile.TemporaryDirectory(dir=directory, prefix=".shelf-copy-") as temp:
                    copy = Path(temp) / "media"
                    shutil.copyfile(source / path, copy)
                    copy.rename(output)
        metadata_path = directory / "book.json"
        if item.metadata and not metadata_path.exists():
            with tempfile.TemporaryDirectory(dir=directory, prefix=".shelf-meta-") as temp:
                metadata_copy = Path(temp) / "book.json"
                write_json(metadata_copy, item.metadata)
                metadata_copy.rename(metadata_path)
    tasks.sort(key=lambda task: task[2])
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        pending = [
            pool.submit(transcode, origin, output, kind, bitrate=args.audio_bitrate,
                        height=args.video_height, encoder=args.video_encoder)
            for origin, output, kind in tasks
        ]
        try:
            for completed, task in enumerate(as_completed(pending), 1):
                task.result()
                if completed % 25 == 0 or completed == len(tasks):
                    print(f"Transcoded {completed}/{len(tasks)} files", flush=True)
        except BaseException:
            for task in pending:
                task.cancel()
            raise


def rebuild(source, dest, items, report, args):
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not args.resume:
        with tempfile.TemporaryDirectory(prefix=".shelf-stage-", dir=dest.parent) as temp:
            stage = Path(temp) / "library"
            stage.mkdir()
            finish_rebuild(source, dest, stage, items, report, args)
        return
    stage = dest.parent / f".{dest.name}.shelf-stage"
    if os.path.lexists(stage) and (stage.is_symlink() or not stage.is_dir()):
        raise ValueError(f"invalid resume directory: {stage}")
    stage.mkdir(exist_ok=True)
    finish_rebuild(source, dest, stage, items, report, args)


def finish_rebuild(source, dest, stage, items, report, args):
    plan_path = stage / ".shelf-rebuild.json"
    if args.resume:
        if plan_path.exists():
            if json.loads(plan_path.read_text(encoding="utf-8")) != report:
                raise ValueError(f"resume plan has changed: {stage}")
        else:
            if any(stage.iterdir()):
                raise ValueError(f"resume directory already contains files: {stage}")
            write_json(plan_path, report)
    materialize(source, stage, items, args)
    if not args.resume:
        write_json(plan_path, report)
    if os.path.lexists(dest):
        raise ValueError(f"output already exists: {dest}")
    stage.rename(dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--hints", type=Path, help="JSON with ignore globs and explicit items")
    parser.add_argument("--dry-run", action="store_true", help="scan and plan without copying files")
    parser.add_argument("--report", type=Path, help="also write the JSON plan to this new file")
    parser.add_argument("--copy-media", action="store_true", help="keep source audio and video unchanged")
    parser.add_argument("--video-height", type=int, choices=(480, 720), default=720)
    parser.add_argument("--video-encoder", choices=("software", "videotoolbox"), default="software")
    parser.add_argument("--audio-bitrate", type=int, choices=(64, 80, 96, 112, 128, 160, 192), default=96)
    parser.add_argument("--jobs", type=int, default=2, help="parallel FFmpeg processes")
    parser.add_argument("--resume", action="store_true", help="keep completed files for a retry with the same plan")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    try:
        source = args.source.expanduser().resolve(strict=True)
        requested_dest = args.dest.expanduser()
        if os.path.lexists(requested_dest):
            raise ValueError(f"output already exists: {requested_dest}")
        dest = requested_dest.resolve()
        if not source.is_dir() or source == dest or source in dest.parents:
            raise ValueError("SOURCE must be a directory and DEST must be outside SOURCE")
        hint_path = args.hints.expanduser().resolve(strict=True) if args.hints else None
        report_path = args.report.expanduser().resolve() if args.report else None
        if report_path and (source in report_path.parents or dest in report_path.parents or report_path == dest):
            raise ValueError("--report must be outside SOURCE and DEST")
        patterns, hints, renames = load_hints(hint_path)
        folders, skipped = scan(source, patterns, hint_path)
        layout = Layout()
        used = add_hints(layout, hints, {path for files in folders.values() for path in files})
        remaining = {folder: [path for path in files if path not in used] for folder, files in folders.items()}
        pairs = add_auto_items(layout, remaining, skipped, source)
        directories = rename_paths((item.directory for item in layout.items), renames)
        for item in layout.items:
            item.directory = directories[item.directory]
        media_outputs(layout.items, args.copy_media)
        report = {
            "source": str(source),
            "counts": dict(Counter(item.kind for item in layout.items)),
            "transcoding": None if args.copy_media else {
                "audio": "mp3", "audio_bitrate_kbps": args.audio_bitrate,
                "video": "h264", "video_height": args.video_height, "video_encoder": args.video_encoder,
            },
            "items": [
                {
                    "path": item.directory.as_posix(), "kind": item.kind, "metadata": item.metadata,
                    "files": {name: origin.as_posix() for name, origin in item.files.items()},
                }
                for item in layout.items
            ],
            "paired": {pdf.as_posix(): [track.as_posix() for track in tracks] for pdf, tracks in pairs.items()},
            "skipped": skipped,
        }
        if report_path:
            write_json(report_path, report)
        if not args.dry_run:
            if not args.copy_media and any(item.kind != "book" or any(
                Path(name).suffix in AUDIO for name in item.files
            ) for item in layout.items) and not shutil.which("ffmpeg"):
                raise ValueError("ffmpeg is required to transcode media")
            rebuild(source, dest, layout.items, report, args)
    except (OSError, ValueError, re.error) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
    counts = ", ".join(f"{count} {kind}" for kind, count in sorted(report["counts"].items()))
    print(f"{'Planned' if args.dry_run else 'Rebuilt'} {len(layout.items)} items ({counts or 'no media'}), "
          f"{len(pairs)} automatic audio matches, {len(skipped)} skipped files")


if __name__ == "__main__":
    main()
