#!/usr/bin/env python3
"""Publishes a library as a site My Pocket Library can browse and download.

    python3 tools/publish-library.py LIBRARY SITE [--include-local-only]

LIBRARY is a library whose folders above the episodes carry `.pocket-dir.json`
(see tools/make-demo-library.py). SITE receives:

- `pocket-dir.json`, the whole tree: every folder's titles, description,
  order and cover, and for each album its episodes, their files and its pack;
- `files/<sha256>.<ext>`, every cover and episode file by its content;
- `packs/<sha256>.tar.gz`, one per album, holding its episode folders.

URLs in `pocket-dir.json` are relative to it, so the same site works from a
local server and from R2. Files are hard-linked when possible. Folders marked
`"distribution": "local-only"` are left out unless `--include-local-only` is
given, for a site that never leaves this computer.
"""

import argparse
import hashlib
import io
import json
import os
import shutil
import sys
import tarfile
import tempfile
from pathlib import Path

DESCRIPTOR = ".pocket-dir.json"
COPIED = ("id", "kind", "order", "title", "description", "language")


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


class Site:
    def __init__(self, root):
        self.root = root
        (root / "files").mkdir(parents=True, exist_ok=True)
        (root / "packs").mkdir(exist_ok=True)

    def add(self, path):
        digest = sha256(path)
        name = f"files/{digest}{path.suffix.lower()}"
        target = self.root / name
        if not target.exists():
            try:
                os.link(path, target)
            except OSError:
                shutil.copy2(path, target)
        return {"url": name, "sha256": digest, "size": path.stat().st_size}


def cover_of(folder):
    for name in ("cover.jpg", "cover.jpeg", "cover.png"):
        if (folder / name).is_file():
            return folder / name
    return None


def episode_files(folder):
    return sorted((p for p in folder.iterdir() if p.is_file() and p.name != ".DS_Store"), key=lambda p: p.name)


def episode_title(folder):
    material = folder / ".material.json"
    if material.exists():
        title = json.loads(material.read_text(encoding="utf-8")).get("title")
        if title:
            return title
    return folder.name


def pack(site, album, episodes):
    """A tar.gz of the album's episode folders, named by its own hash."""
    with tempfile.NamedTemporaryFile(dir=site.root / "packs", suffix=".part", delete=False) as tmp:
        with tarfile.open(fileobj=tmp, mode="w:gz", compresslevel=6, format=tarfile.PAX_FORMAT) as tar:
            for folder in episodes:
                for path in episode_files(folder):
                    info = tar.gettarinfo(str(path), arcname=f"{folder.name}/{path.name}")
                    info.uid = info.gid = 0
                    info.uname = info.gname = ""
                    info.mtime = 0
                    with open(path, "rb") as f:
                        tar.addfile(info, f)
        part = Path(tmp.name)
    digest = sha256(part)
    name = f"packs/{digest}.tar.gz"
    os.replace(part, site.root / name)
    installed = sum(p.stat().st_size for folder in episodes for p in episode_files(folder))
    return {"url": name, "sha256": digest, "size": (site.root / name).stat().st_size, "installed_size": installed}


def walk(site, library, folder, nodes, include_local):
    descriptor = folder / DESCRIPTOR
    if not descriptor.exists():
        return
    info = json.loads(descriptor.read_text(encoding="utf-8"))
    if info.get("distribution") == "local-only" and not include_local:
        return
    node = {"path": folder.relative_to(library).as_posix()}
    node.update({key: info[key] for key in COPIED if key in info})
    cover = cover_of(folder)
    if cover:
        node["cover"] = site.add(cover)
    nodes.append(node)
    children = sorted((p for p in folder.iterdir() if p.is_dir() and not p.name.startswith(".")), key=lambda p: p.name)
    if info.get("kind") != "album":
        for child in children:
            walk(site, library, child, nodes, include_local)
        return
    episodes = [c for c in children if any(p.suffix.lower() in {".mp3", ".ogg", ".m4a", ".flac", ".wav", ".opus"} for p in c.iterdir())]
    node["episodes"] = [
        {"dir": e.name, "title": episode_title(e), "files": [dict(name=p.name, **site.add(p)) for p in episode_files(e)]}
        for e in episodes
    ]
    contents = json.dumps(node["episodes"], sort_keys=True).encode()
    node["edition"] = hashlib.sha256(contents).hexdigest()[:16]
    node["pack"] = pack(site, folder, episodes)
    print(f"{node['path']}: {len(episodes)} episodes, pack {node['pack']['size'] / 1e6:.1f} MB", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("library", type=Path)
    parser.add_argument("site", type=Path)
    parser.add_argument("--include-local-only", action="store_true")
    args = parser.parse_args()
    library, site = args.library.expanduser(), Site(args.site.expanduser())
    nodes = []
    for top in sorted(p for p in library.iterdir() if p.is_dir() and not p.name.startswith(".")):
        walk(site, library, top, nodes, args.include_local_only)
    if not nodes:
        sys.exit(f"no {DESCRIPTOR} under {library}")
    body = {"version": 1, "nodes": nodes}
    body["catalog"] = hashlib.sha256(json.dumps(nodes, sort_keys=True).encode()).hexdigest()[:16]
    out = io.StringIO()
    json.dump(body, out, ensure_ascii=False, indent=1)
    tmp = site.root / "pocket-dir.json.part"
    tmp.write_text(out.getvalue() + "\n", encoding="utf-8")
    os.replace(tmp, site.root / "pocket-dir.json")
    print(f"wrote {site.root / 'pocket-dir.json'}: {len(nodes)} folders, catalog {body['catalog']}")


if __name__ == "__main__":
    main()
