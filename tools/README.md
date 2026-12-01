# Rebuild a Shelf library

Run from the repository root with Python 3.9 or newer. `DEST` must be a new directory outside `SOURCE`. The original files stay in place. Both `--dry-run` and `--hints` are optional.

```sh
python3 tools/rebuild-library.py ~/Downloads/English ~/Downloads/shelf \
  --dry-run --report ~/Downloads/shelf-plan.json
python3 tools/rebuild-library.py ~/Downloads/English ~/Downloads/shelf \
  --hints hints.json
python3 tools/check-library.py ~/Downloads/shelf
```

The scanner visits nested folders even when they contain media directly. It puts each PDF in its own book, groups numbered images into books, and gives audio and video separate items when a folder mixes them. Existing books keep their page audio. Other PDFs can pick up audio with a unique nearby title match or a uniquely matching monthly audio folder. Those matches remain ordinary audio tracks. Use hints to assign tracks to actual PDF pages.

Every rebuilt library includes `.shelf-rebuild.json` with the output paths, source mappings, automatic matches, and skipped files. Use `--report` to save that plan to a separate file, including during a dry run. The rebuilder copies supported media as-is. For video resolution, codecs, and other playback requirements, check the result with `check-library.py` and see [the format guide](../docs/library-format.md#formats) and `normalize.py`.

## JSON hints

Paths use `/` and are relative to the source in `ignore` and `files` values, and relative to the output in `path`. `ignore` takes case-sensitive glob patterns. Each explicit item maps output filenames to exact source files and can also supply `book.json` metadata. Files assigned by a hint are excluded from automatic grouping.

```json
{
  "ignore": ["downloads/*.partial", "old material/*"],
  "items": [
    {
      "path": "Picture books/Animals",
      "files": {
        "book.pdf": "books/Animals.pdf",
        "p003 Introducing animals.mp3": "recordings/Track 01.mp3",
        "p004-1 At the farm.mp3": "recordings/Track 02.mp3",
        "cover.jpg": "covers/Animals.jpg"
      },
      "metadata": {
        "title": "Animals",
        "kind": "picture",
        "auto_turn": true
      }
    }
  ]
}
```

Each hinted directory must follow Shelf's item structure. The output filename extension must match the source. Page numbers refer to the document or image sequence, starting at 1. For instance, `p003` refers to the third PDF page, including any cover or front matter. A source file may appear in more than one hinted item if you want to reuse it.
