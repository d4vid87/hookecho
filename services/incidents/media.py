"""Decode only supported formats and publish bounded derivatives without input metadata."""
import json
import subprocess
import tempfile
from pathlib import Path

from incidents import Invalid, MIB

FORMATS = {"image/jpeg": "mjpeg", "image/png": "png_pipe", "video/mp4": "mov", "video/webm": "matroska"}


def invoke(program, input_args, path, args, *, timeout):
    command = [
        "prlimit", "--as=1610612736", "--cpu=25", "--fsize=26214400", "--nofile=64", "--",
        program, "-v", "error", "-protocol_whitelist", "file,pipe",
        *input_args, "-i", str(path), *args,
    ]
    return subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          timeout=timeout, check=True).stdout


def normalize(kind, media):
    video = kind.startswith("video/")
    with tempfile.TemporaryDirectory() as directory:
        source = Path(directory) / "input"
        source.write_bytes(media)
        args = ["-f", FORMATS[kind]]
        try:
            meta = json.loads(invoke("ffprobe", args, source,
                ["-select_streams", "v:0", "-show_entries", "stream=width,height:format=duration",
                 "-of", "json"], timeout=8))
            stream = meta["streams"][0]
            if not 0 < stream["width"] * stream["height"] <= 32_000_000:
                raise ValueError("size")
            if video and not 0 < float(meta["format"]["duration"]) <= 30:
                raise ValueError("duration")
            output = Path(directory) / ("clean.mp4" if video else "clean.jpg")
            video_args = ["-t", "30", "-r", "24", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-movflags", "+faststart"] if video else ["-frames:v", "1", "-q:v", "3"]
            invoke("ffmpeg", ["-threads", "2", *args], source,
                   ["-map", "0:v:0", "-map_metadata", "-1", "-map_chapters", "-1", "-an", "-sn", "-dn",
                    "-filter_threads", "1", "-vf", "scale=w='min(1280,iw)':h='min(1280,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
                    "-threads", "2", *video_args, str(output)], timeout=35)
            data = output.read_bytes()
            if not 0 < len(data) <= 25 * MIB:
                raise ValueError("derivative")
        except (OSError, subprocess.SubprocessError, KeyError, IndexError, ValueError) as error:
            raise Invalid("Could not prepare media. Use a JPEG, PNG, or a video of 30 seconds or less.") from error
        return ("video/mp4" if video else "image/jpeg", data)
