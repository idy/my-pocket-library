import math
import os
import re
import subprocess
import tempfile
from pathlib import Path

LOUDNESS = re.compile(r"^\s*I:\s+(-?\d+(?:\.\d+)?|-inf) LUFS", re.MULTILINE)
PEAK = re.compile(r"^\s*Peak:\s+(-?\d+(?:\.\d+)?|-inf) dBFS", re.MULTILINE)


def audio_gain(source):
    result = subprocess.run(
        [
            "ffmpeg", "-nostdin", "-nostats", "-loglevel", "info", "-filter_threads", "1", "-i", str(source),
            "-map", "0:a:0", "-af", "aformat=channel_layouts=stereo,ebur128=peak=sample:framelog=verbose",
            "-f", "null", "-",
        ],
        capture_output=True, encoding="utf-8", errors="replace",
    )
    if result.returncode:
        raise ValueError(f"could not measure audio in {source}: {result.stderr.strip()[-500:]}")
    loudness, peak = LOUDNESS.search(result.stderr), PEAK.search(result.stderr)
    if loudness and peak and all(math.isfinite(float(match[1])) for match in (loudness, peak)):
        gain = min(-16 - float(loudness[1]), -2 - float(peak[1]))
        return f"volume={gain:.1f}dB"
    return "anull"


def video_options(height, encoder):
    width = 854 if height == 480 else 1280
    fps = "fps='min(30,source_fps)'"
    if encoder == "videotoolbox":
        scale = f"min(1,min({width}/iw,{height}/ih))"
        filters = f"scale_vt=w='trunc(iw*{scale}/2)*2':h='trunc(ih*{scale}/2)*2',{fps}"
        input_options = ["-hwaccel", "videotoolbox", "-hwaccel_output_format", "videotoolbox_vld"]
        codec = ["-c:v", "h264_videotoolbox", "-b:v", "750k", "-prio_speed", "1", "-bf", "0"]
    else:
        filters = (
            f"scale='min({width},iw)':'min({height},ih)':"
            f"force_original_aspect_ratio=decrease:force_divisible_by=2,{fps}"
        )
        input_options = ["-threads", "2", "-filter_threads", "1"]
        codec = ["-c:v", "libx264", "-preset", "fast", "-crf", "23", "-pix_fmt", "yuv420p", "-threads", "2"]
    return input_options, ["-vf", filters, *codec, "-profile:v", "main"]


def transcode(source, output, kind, *, bitrate=96, height=720, encoder="software"):
    if kind == "audio":
        input_options = ["-filter_threads", "1"]
        codec = "libmp3lame" if output.suffix == ".mp3" else "aac"
        output_options = ["-map", "0:a:0", "-c:a", codec]
        audio_filter = f"aformat=channel_layouts=stereo,{audio_gain(source)}"
    else:
        input_options, video = video_options(height, encoder)
        output_options = [
            "-map", "0:v:0", "-map", "0:a?", *video, "-c:a", "aac", "-movflags", "+faststart",
        ]
        audio_filter = "dynaudnorm=framelen=500:gausssize=31:peak=0.8:targetrms=0.16"
    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".shelf-media-") as temp:
        temporary_output = Path(temp) / ("media" + output.suffix)
        result = subprocess.run(
            [
                "ffmpeg", "-nostdin", "-loglevel", "error", "-y", *input_options, "-i", str(source),
                "-map_metadata", "-1", *output_options, "-af", audio_filter, "-ar", "44100",
                "-ac", "2", "-b:a", f"{bitrate}k", str(temporary_output),
            ],
            capture_output=True, encoding="utf-8", errors="replace",
        )
        if result.returncode == 0:
            os.replace(temporary_output, output)
            return
        if kind == "video" and encoder == "videotoolbox":
            transcode(source, output, kind, bitrate=bitrate, height=height)
            return
        raise ValueError(f"could not transcode {source}: {result.stderr.strip()[-500:]}")
