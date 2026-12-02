#!/usr/bin/env python3
"""Builds the small demo library used to develop online browsing and downloads.

    python3 tools/make-demo-library.py SOURCE DEST ASSETS

SOURCE is the full local library (`~/Downloads/My Pocket Library`), DEST a new
directory, and ASSETS holds what the source lacks: `covers/<node>.jpg` and
`subtitles/<episode>.srt`. Media are hard-linked when possible, so the demo
takes almost no space. PDFs, articles and quizzes are left out.

Every directory above the episodes has a `.pocket-dir.json` with its titles,
description and kind; `kind: album` marks the unit a download installs. Each
episode is a directory of audio, `.subtitles.srt` and `.material.json`.
"""

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

HAIVIVI = "Haivivi Library"


def section(node, order, zh, en, about_zh, about_en, language, cover, local_only=False, children=()):
    return dict(node=node, kind="section", order=order, title={"zh": zh, "en": en},
                description={"zh": about_zh, "en": about_en}, language=language, cover=cover,
                local_only=local_only, children=list(children))


def album(node, order, zh, en, about_zh, about_en, language, cover, episodes):
    return dict(node=node, kind="album", order=order, title={"zh": zh, "en": en},
                description={"zh": about_zh, "en": about_en}, language=language, cover=cover,
                episodes=episodes)


def bbc(year, names):
    return [dict(source=f"BBC 6 Minute English/{year}/{name}", style="bbc") for name in names]


def raz(level, names, srt):
    return [dict(source=f"RAZ/{level}/{name}", style="raz", srt=s) for name, s in zip(names, srt)]


def haivivi(book, language, chapters):
    folder = "English" if language == "en" else "简体中文"
    return [dict(source=f"{HAIVIVI}/{book}/{folder}/{file}", style="haivivi", language=language, srt=srt)
            for file, srt in chapters]


TREE = [
    section("zh", 1, "中文阅读", "Chinese Reading", "用中文听故事、读经典。", "Stories and classics in Chinese.", "zh", "zh", children=[
        section("haivivi", 1, "Haivivi 图书馆", "Haivivi Library", "经典童书，一章一章听。", "Classic children's books, chapter by chapter.", "zh", "zh-haivivi", children=[
            album("wind-in-the-willows", 1, "柳林风声", "The Wind in the Willows", "鼹鼠、河鼠、獾和蟾蜍在河岸边的故事。", "Mole, Rat, Badger and Toad along the river bank.", "zh", "willows",
                  haivivi("柳林风声", "zh", [("001 第一章 河岸.ogg", "zh-willows-01"), ("002 第二章 大路朝天.ogg", "zh-willows-02")])),
            album("peter-pan", 2, "彼得·潘", "Peter Pan", "永远长不大的男孩，带着孩子们飞向梦幻岛。", "The boy who never grows up flies the children to Neverland.", "zh", "peterpan",
                  haivivi("彼得·潘", "zh", [("001 第一章 彼得闯了进来.ogg", "zh-peterpan-01"), ("002 第二章 影子.ogg", "zh-peterpan-02")])),
        ]),
    ]),
    section("en", 2, "英文阅读", "English Reading", "分级读物、经典故事和英语节目。", "Leveled readers, classic stories and English shows.", "en", "en", children=[
        section("raz", 1, "RAZ 分级阅读", "RAZ Leveled Readers", "从 Level AA 开始，一级一级往上读。", "Climb level by level, starting at AA.", "en", "raz", local_only=True, children=[
            album("level-aa", 1, "Level AA", "Level AA", "最简单的一级，一页一句。", "The first level: one line a page.", "en", "raz-level-aa",
                  raz("Level AA", ["At the lake", "Big"], ["raz-aa-at-the-lake", "raz-aa-big"])),
            album("level-a", 2, "Level A", "Level A", "短句和常见词。", "Short sentences and sight words.", "en", "raz-level-a",
                  raz("Level A", ["A Fish Sees", "All Kinds of Faces"], ["raz-a-a-fish-sees", "raz-a-all-kinds-of-faces"])),
        ]),
        section("bbc", 2, "BBC 6 Minute English", "BBC 6 Minute English", "每期六分钟的英语对话。", "Six minutes of English conversation each week.", "en", "bbc", local_only=True, children=[
            album("2015", 1, "2015", "2015", "2015 年的节目。", "Episodes from 2015.", "en", "bbc-2015",
                  bbc(2015, ["2015-01-01 Time capsules", "2015-01-08 Bullying or normal competition？"])),
            album("2016", 2, "2016", "2016", "2016 年的节目。", "Episodes from 2016.", "en", "bbc-2016",
                  bbc(2016, ["2016-01-07 Asking the right questions", "2016-01-14 Is modern life making us tired？"])),
        ]),
        section("haivivi", 3, "Haivivi Library", "Haivivi Library", "经典童书，一章一章听。", "Classic children's books, chapter by chapter.", "en", "en-haivivi", children=[
            album("wind-in-the-willows", 1, "柳林风声", "The Wind in the Willows", "鼹鼠、河鼠、獾和蟾蜍在河岸边的故事。", "Mole, Rat, Badger and Toad along the river bank.", "en", "willows",
                  haivivi("柳林风声", "en", [("001 I. THE RIVER BANK.ogg", "en-willows-01"), ("002 II. THE OPEN ROAD.ogg", "en-willows-02")])),
            album("peter-pan", 2, "彼得·潘", "Peter Pan", "永远长不大的男孩，带着孩子们飞向梦幻岛。", "The boy who never grows up flies the children to Neverland.", "en", "peterpan",
                  haivivi("彼得·潘", "en", [("001 Chapter I. PETER BREAKS THROUGH.ogg", "en-peterpan-01"), ("002 Chapter II. THE SHADOW.ogg", "en-peterpan-02")])),
        ]),
    ]),
]

ROMAN = re.compile(r"^[IVXLC]+\.?$")


def chapter_title(stem):
    words = stem.split(" ")
    return " ".join(w if ROMAN.match(w) else w.capitalize() for w in words)


def place(src, dst):
    dst.parent.mkdir(parents=True, exist_ok=True)
    try:
        os.link(src, dst)
    except OSError:
        shutil.copy2(src, dst)


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def cover(assets, name, dst_dir):
    for ext in ("jpg", "png"):
        src = assets / "covers" / f"{name}.{ext}"
        if src.exists():
            place(src, dst_dir / f"cover.{ext}")
            return
    print(f"warning: no cover for {name}", file=sys.stderr)


def material(source_dir):
    path = source_dir / ".material.json"
    if not path.exists():
        return {}
    keep = ("title", "language", "kind", "tags", "difficulty", "vocabulary", "text_origin", "audio_origin")
    data = json.loads(path.read_text(encoding="utf-8"))
    return {key: data[key] for key in keep if key in data}


def pdf_cover(pdf, dst_dir):
    stem = dst_dir / "cover"
    subprocess.run(["pdftoppm", "-f", "1", "-l", "1", "-singlefile", "-jpeg", "-scale-to", "480", str(pdf), str(stem)], check=True)


def episode(source, assets, parent, spec):
    src = source / spec["source"]
    style = spec["style"]
    if style == "haivivi":
        number, _, name = src.stem.partition(" ")
        title = chapter_title(name) if spec["language"] == "en" else name
        dst = parent / f"{number} {title}"
        place(src, dst / f"{number} {title}{src.suffix}")
        meta = {"title": title, "language": spec["language"], "kind": "story", "tags": ["classic", "chapter-book"],
                "audio_origin": "recorded"}
        audio = [f"{number} {title}{src.suffix}"]
    else:
        dst = parent / src.name
        meta = material(src)
        tracks = sorted(p for p in src.iterdir() if p.suffix.lower() == ".mp3")
        audio = []
        for index, track in enumerate(tracks, 1):
            name = f"{index:02d}.mp3" if style == "bbc" else track.name
            place(track, dst / name)
            audio.append(name)
        if style == "raz" and (src / "book.pdf").exists():
            pdf_cover(src / "book.pdf", dst)
    if "srt" in spec:
        place(assets / "subtitles" / f"{spec['srt']}.srt", dst / ".subtitles.srt")
        meta["text_origin"] = "asr"
    else:
        place(src / ".subtitles.srt", dst / ".subtitles.srt")
    meta.update({"version": 1, "audio": audio, "subtitles": ".subtitles.srt"})
    write_json(dst / ".material.json", dict(sorted(meta.items(), key=lambda kv: kv[0] != "version")))


def build(node, source, assets, parent, ids):
    ids = ids + [node["node"]]
    here = parent / node["node"]
    here.mkdir(parents=True)
    descriptor = {"version": 1, "id": "/".join(ids), "kind": node["kind"], "order": node["order"],
                  "title": node["title"], "description": node["description"], "language": node["language"]}
    if len(ids) == 1 or node.get("local_only"):
        descriptor["distribution"] = "local-only"
    write_json(here / ".pocket-dir.json", descriptor)
    cover(assets, node["cover"], here)
    for child in node.get("children", []):
        build(child, source, assets, here, ids)
    for spec in node.get("episodes", []):
        episode(source, assets, here, spec)


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    source, dest, assets = (Path(a).expanduser() for a in sys.argv[1:])
    if dest.exists():
        sys.exit(f"{dest} already exists")
    dest.mkdir(parents=True)
    for node in TREE:
        build(node, source, assets, dest, [])
    count = sum(1 for _ in dest.rglob(".material.json"))
    print(f"wrote {dest}: {count} episodes")


if __name__ == "__main__":
    main()
