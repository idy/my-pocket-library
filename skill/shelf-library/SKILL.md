---
name: shelf-library
description: Organize and convert a local folder of books, page images, audio, or video into a library for My Pocket Library. Use when asked to import mixed downloads into idy/my-pocket-library, clean up a My Pocket Library folder layout, or rebuild a library with optional JSON hints.
---

# Build a library for My Pocket Library

## Set up

Resolve the source, destination, and any hints JSON relative to the user's working directory before locating the tools. Use a new destination outside the source. If none is specified, use a sibling named `<source-name>-shelf`, with a numeric suffix if that path is taken. If the user explicitly names an existing destination, ask for a new path.

Use an available `idy/my-pocket-library` checkout containing `tools/rebuild-library.py` and `tools/check-library.py`. When invoked from a GitHub URL or a standalone install without a checkout, clone the official repository into a temporary directory:

```sh
scratch=$(mktemp -d)
shelf_root="$scratch/shelf"
git clone --depth 1 https://github.com/idy/my-pocket-library.git "$shelf_root"
```

Set `shelf_root` to the checkout's absolute path. Read `tools/README.md` for options and the hints schema, and `docs/library-format.md` for the layout. Use Python 3.9 or newer. FFmpeg is needed for transcoding and `ffprobe` for checking codecs and dimensions. Keep the user's media and reports local.

## Preview and tidy

Run a dry run with a fresh report path in a temporary directory. Include `--hints "$hints"` if the user provided a hints file.

```sh
python3 "$shelf_root/tools/rebuild-library.py" "$source" "$dest" \
  --dry-run --report "$plan"
```

Read the report's item paths and types, source mappings, automatic pairings, and skips. Treat the output tree as the menu a child will browse. Keep recognizable series, levels, dates, and titles. Remove redundant download wrappers, repeated folder names, and transfer labels. Use sequential `rename` rules to clean paths and explicit `items` to correct supported groupings. Keep supplied hints intact and save any revisions separately. Bind audio to a `pNNN` filename only when its actual page is known.

Rerun the preview after adjusting hints. Resolve duplicate or nested item paths. If no items were found, report that outcome and check the skips before writing a library.

## Convert and check

Run the rebuilder with the same source, destination and effective hints as the final preview. For a large conversion, keep `--resume` and the same options on any retry.

```sh
python3 "$shelf_root/tools/rebuild-library.py" "$source" "$dest" --resume
python3 "$shelf_root/tools/check-library.py" "$dest"
```

Add `--hints "$hints"` to the rebuild command when applicable. The defaults normalize and compress audio to 96 kb/s MP3 and convert video to H.264 MP4 at up to 1280×720 and 30 fps. Use `--video-height 480` when the user requests 480p or prioritizes smooth handheld playback.

Review the checker output before reporting success. Report the output path, a short sample of the cleaned tree, item counts, and any important skips, uncertain matches, or checker findings. Include the handheld playback warning if the checker reports stutter at 720p. The output's `.shelf-rebuild.json` records the full mapping.

## Covers

The shelf shows covers whole, in their own shape, with the title written below. Give every collection folder a `cover.jpg`, and every item that has no cover or picture first page of its own: albums, podcasts, stories and other transcripts, which otherwise show their collection's cover. Keep a publisher's cover when the source has one. Otherwise create a tall 3:4 illustration, at least 600×800, of the collection's or item's subject. Leave words, numbers and logos out of it, keep its subject in the middle, and keep a consistent style across one collection. Generate images only with an image tool the user has made available, and only on the user's request. Report which covers were generated.
