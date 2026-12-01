# Rebuild a library for My Pocket Library

Run from the repository root with Python 3.9 or newer and FFmpeg. `DEST` must be a new directory outside `SOURCE`. The original files stay in place. Both `--dry-run` and `--hints` are optional.

```sh
python3 tools/rebuild-library.py ~/Downloads/English ~/Downloads/shelf \
  --dry-run --report ~/Downloads/shelf-plan.json
python3 tools/rebuild-library.py ~/Downloads/English ~/Downloads/shelf \
  --hints hints.json
python3 tools/check-library.py ~/Downloads/shelf
```

The scanner visits nested folders even when they contain media directly. It puts each PDF in its own book, groups numbered images into books, and gives audio and video separate items when a folder mixes them. Existing books keep their page audio. Other PDFs can pick up audio with a unique nearby title match or a uniquely matching monthly audio folder. Those matches remain ordinary audio tracks. Use hints to assign tracks to actual PDF pages.

Every rebuilt library includes `.shelf-rebuild.json` with the output paths, source mappings, automatic matches, and skipped files. Use `--report` to save that plan to a separate file, including during a dry run.

The default output is MP3 at 96 kb/s and H.264 MP4 at up to 1280×720 and 30 fps, with AAC audio. MP3 tracks target -16 LUFS with headroom for peaks. Video audio is leveled and the picture keeps its aspect ratio. Set `--audio-bitrate 128` for more audio bitrate or `--video-height 480` for an 854×480 limit. Use `--copy-media` to preserve the source formats. The copy and dry-run modes do not require FFmpeg.

For a large library, use `--resume` so successful conversions are kept if you interrupt the run. Rerun the same command with the same source and hints. Use `--jobs` to control parallel FFmpeg processes. On macOS, `--video-encoder videotoolbox` enables hardware video conversion when available.

## JSON hints

Paths use `/` and are relative to the source in `ignore` and `files` values, and relative to the output in `path`. `ignore` takes case-sensitive glob patterns. Each explicit item maps output filenames to exact source files and can also supply `book.json` metadata. Files assigned by a hint are excluded from automatic grouping.

`rename` rules apply Python regular-expression substitutions to every planned item path in order. Use them to rename whole series, shorten long download names, or remove redundant grouping folders. Duplicate item paths and items nested inside other items are rejected.

```json
{
  "ignore": ["downloads/*.partial", "old material/*"],
  "rename": [
    {"pattern": "^Downloaded Readers/(.*)/PDFs/", "replacement": "Readers/\\1/"}
  ],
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

Each hinted directory must follow My Pocket Library's item structure. Use the source extension in the hint. Transcoding changes the extension to `.mp3` or `.mp4` as appropriate. Page numbers refer to the document or image sequence, starting at 1. For instance, `p003` refers to the third PDF page, including any cover or front matter. A source file may appear in more than one hinted item if you want to reuse it.
