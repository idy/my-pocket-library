# Library format

[简体中文](library-format.zh-CN.md)

My Pocket Library stores its official catalogue and downloads inside `$GIZLET_SHARED_DIR/library/`.
Custom catalogues and launchers without `GIZLET_SHARED_DIR` use `$GIZLET_SAVE_DIR/library/`.
Its folders are the shelf's own tree, organised the way a child should browse,
for example by kind, series and level. This document describes that folder format
and the authoring tools used to prepare catalogues.

## Items

A folder that holds media files directly is one **item**. Folders above
items only group them; folders inside an item are not read. Files directly in
the library folder are not read either.

| Item | Holds | Opens as |
| --- | --- | --- |
| Book | One PDF, or images named by number: `001.jpg`, `002.jpg` … (`.jpg`, `.jpeg`, `.png`) | Pages, with each page's audio |
| Album | Audio files only | A track list |
| Video set | Video files, and no pages | A list of videos, played one after another |

`cover.jpg` or `cover.png` is the item's cover, and a folder's own cover is
its card on the shelf. The shelf shows each cover whole, in its own shape;
tall 3:4 pictures without words suit it best, as the title is written below.
An item without a cover shows its first page; an album, a video set or an
item read as text without one takes the cover of the nearest folder above
it, and otherwise a drawn icon. A folder without a cover shows its first
books' covers fanned out.

## Audio for pages

An audio file named `pNNN` belongs to page NNN of the book. Pages are counted
as the PDF's own page order (the first page of the file is page 1), not by
the numbers printed on them.

| Name | Means |
| --- | --- |
| `p001.mp3` | Page 1 |
| `p012-1.mp3`, `p012-2.mp3` | Page 12, parts 1 and 2, played in that order |
| `p012-1 Let's talk.mp3` | Page 12, part 1, titled "Let's talk" |
| `01 Hello song.mp3` | A plain track, titled "Hello song" |

The `p` may be upper or lower case, and the number has one to four digits.
Plain tracks play in natural order (`2` before `10`) after the page tracks.

- **Picture books.** When every page with audio has exactly one track and
  there are no plain tracks, the book reads itself: opening it plays the
  page, and the end of a page's audio turns to the next page.
- **Textbooks.** Otherwise A plays the page's tracks, and pages turn only
  by hand.

## Text

An item can carry its words as `subtitles.srt`, timed against its audio
played in order as one recording (so `p001.mp3` … `p004.mp3` share one
timeline), or as `article.txt` in UTF-8. Either name may start with a dot.

- **With subtitles**, a book or album opens as captions instead of pages:
  the line being spoken is large, the lines around it smaller, and Left and
  Right go to the previous and next line. Its PDF is left for printing.
- **With only an article**, it opens as text that scrolls with the audio
  when `.material.json` names a `kind` other than `picture-book` or
  `textbook`, such as `story` or `podcast`. Otherwise it keeps its pages.

Without its own `cover.jpg`, an item read as text never shows its first
page: it takes its folder's cover, as above.

## book.json

Optional, beside the item's files:

```json
{
  "title": "Grade 3 Unit 1",
  "series": "PEP",
  "level": "Grade 3",
  "kind": "textbook",
  "auto_turn": false
}
```

| Field | Effect |
| --- | --- |
| `title` | The name shown instead of the folder's |
| `series`, `level` | Kept with the item |
| `kind` | `picture` turns pages with the audio; `textbook` does not |
| `auto_turn` | `true` or `false`, overriding the rule above |

## Formats

| Kind | Plays | Recommended |
| --- | --- | --- |
| Audio | MP3, AAC/ALAC (`.m4a`, `.aac`), Vorbis and Opus (`.ogg`, `.opus`), FLAC, WAV | MP3 128 kb/s, loudness -16 LUFS |
| Video | H.264, HEVC, VP8, VP9 in MP4, MKV, WebM or MOV | H.264 at most 854×480, AAC, MP4 with faststart |
| Pages | PDF, JPEG, PNG | Scanned books as JPEG pages about 1280 px wide |

WMA, WMV, RMVB, AVI and FLV do not play. The handheld decodes video on its
CPU: 480p plays smoothly, 720p may stutter, 1080p does not keep up.

## Tools

Use [rebuild-library.py](../tools/README.md) to scan a folder of mixed downloads and create a new library for My Pocket Library. You can preview its plan and provide JSON hints for file and page assignments.

Run these on a computer with Python 3 and, for converting, ffmpeg.

```sh
python3 tools/check-library.py ./samples/library
python3 tools/normalize.py ~/Downloads/English ~/Library-ready
```

`check-library.py` lists each item as My Pocket Library will read it and reports
mistakes, such as audio for a page the book lacks. With ffprobe installed it
also checks codecs and video sizes. `normalize.py` copies a folder tree,
converting audio to MP3 at -16 LUFS and video to 480p H.264 MP4, and copies
PDFs, pictures and `book.json` unchanged.

## Example

```text
English/
├─ Picture books/RAZ/Level A/Big and Small/
│  ├─ book.pdf
│  ├─ p001.mp3 … p010.mp3
│  └─ cover.jpg
├─ Textbooks/PEP/Grade 3 Volume 1/Unit 1/
│  ├─ book.pdf
│  ├─ p002 Let's talk.mp3
│  ├─ p003-1 Let's learn.mp3
│  ├─ p003-2 Let's chant.mp3
│  └─ book.json             {"kind": "textbook"}
├─ Songs/Super Simple/
│  ├─ 01 Hello.mp3 …
│  └─ cover.jpg
└─ Videos/Peppa/
   ├─ S01E01.mp4 …
   └─ cover.jpg
```

## Progress

Reading progress belongs to the handheld's profile, not to the files. Each
item is known by its content (its size and its first and last 64 KiB), so a
renamed or moved item keeps its progress, and an item copied back after it
was deleted continues where it was left. Settings → Rebuild library reads
every file again.
