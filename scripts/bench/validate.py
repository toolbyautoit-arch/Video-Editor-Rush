"""Check Rush/Shotcut exports. Example:
python scripts/bench/validate.py --reference target/compare/source.mp4 shotcut.mp4 rush.mp4 --psnr
"""

import argparse
from array import array
from collections import Counter
from fractions import Fraction
import json
import math
from pathlib import Path
import re
import subprocess
import sys

from bench_paths import binary

SECONDS, RATE, FRAMES = 20, 48000, 600
AAC_TOLERANCE = 1024 / RATE  # One AAC packet for encoder padding.


def run(*args):
    result = subprocess.run(args, capture_output=True)
    if result.returncode:
        raise ValueError(result.stderr.decode(errors="replace").strip() or f"{args[0]} failed")
    return result


def decode(path, *args):
    return run(binary("ffmpeg"), "-nostdin", "-v", "error", "-xerror", "-i", path, *args, "pipe:1").stdout


def check_format(path, errors):
    data = json.loads(run(binary("ffprobe"), "-v", "error", "-show_streams", "-show_format",
                          "-of", "json", path).stdout)
    fmt = data["format"]
    brand = fmt.get("tags", {}).get("major_brand", "").strip()
    if "mp4" not in fmt["format_name"].split(",") or brand in ("qt", "M4A") or brand.startswith("3g"):
        errors.append(f"not MP4 ({fmt['format_name']}, {brand})")
    streams = data["streams"]
    for kind in ("video", "audio"):
        if sum(s["codec_type"] == kind for s in streams) != 1:
            raise ValueError(f"expected one {kind} stream")
    video = next(s for s in streams if s["codec_type"] == "video")
    audio = next(s for s in streams if s["codec_type"] == "audio")
    fps = video.get("avg_frame_rate", "0/0")
    print(f"  {video['width']}x{video['height']} {fps} fps; "
          f"{audio['codec_name']} {audio['sample_rate']} Hz {audio['channels']} ch")
    if ((video["width"], video["height"]) != (1920, 1080) or Fraction(fps) != 30
            or video.get("field_order", "unknown") not in ("progressive", "unknown")):
        errors.append("expected 1080p30")
    if (audio["codec_name"], audio["sample_rate"], audio["channels"]) != ("aac", "48000", 2):
        errors.append("expected stereo AAC at 48 kHz")
    for name, stream, tolerance in (("MP4", fmt, AAC_TOLERANCE), ("video", video, 0.001),
                                    ("audio", audio, AAC_TOLERANCE)):
        duration = float(stream["duration"])
        if not abs(duration - SECONDS) <= tolerance + 1e-6:
            errors.append(f"{name} duration {duration:.6f}s, expected 20s")
    print(f"  duration: video {video['duration']}s, audio {audio['duration']}s")


def check_frames(path, errors):
    # No rate conversion: each pair of central scanlines is one presented frame.
    rows = decode(path, "-map", "0:v:0", "-vf", "crop=1920:2:0:540,format=gray",
                  "-fps_mode", "passthrough", "-f", "rawvideo")
    stride = 1920 * 2
    if len(rows) % stride:
        raise ValueError("partial raw video frame")
    ids, unclear = [], []
    for start in range(0, len(rows), stride):
        boxes = rows[start + 96:start + 1920:192]
        if any(48 < y < 208 for y in boxes):
            unclear.append(len(ids))
        ids.append(sum(1 << bit for bit, y in enumerate(boxes) if y >= 128))
    expected = list(range(FRAMES))
    print(f"  decoded {len(ids)}/{FRAMES} frames; sequence 0..599: {'OK' if ids == expected else 'FAIL'}")
    if ids != expected:
        counts = Counter(ids)
        first = next((i for i, n in enumerate(ids) if i != n), min(len(ids), FRAMES))
        got = ids[first] if first < len(ids) else "EOF"
        duplicates = {n: count for n, count in counts.items() if count > 1}
        errors.append(f"first mismatch at index {first}: got {got}; gaps={sorted(set(expected) - counts.keys())}, "
                      f"duplicate counts={duplicates}, "
                      f"out of range={sorted(counts.keys() - set(expected))}")
    if unclear:
        errors.append(f"ambiguous markers at indices {unclear}")


def read_audio(path):
    pcm = array("h", decode(path, "-map", "0:a:0", "-ac", "2", "-ar", str(RATE), "-f", "s16le"))
    if not pcm or len(pcm) % 2:
        raise ValueError("empty or partial stereo audio")
    return pcm[::2], pcm[1::2]


def rms(samples):
    return math.sqrt(sum(x * x for x in samples) / len(samples))


def check_audio(path, reference, errors):
    channels = read_audio(path)
    duration = len(channels[0]) / RATE
    print(f"  decoded audio {duration:.6f}s (reference {len(reference[0]) / RATE:.6f}s)")
    if any(abs(len(channels[0]) - n) > 1024 for n in (SECONDS * RATE, len(reference[0]))):
        errors.append("decoded audio duration differs by more than one AAC packet")
    for label, x, y in zip("LR", channels, reference):
        # Allow a fixed phase shift of half a 440 Hz cycle either way, then
        # compare level and normalized correlation in each 100 ms window.
        window = RATE // 10
        lag = math.ceil(RATE / (2 * 440))
        offset = max(range(-lag, lag + 1), key=lambda d: sum(
            a * b for a, b in zip(x[window + d:2 * window + d], y[window:2 * window])))
        size = min(len(x), len(y), SECONDS * RATE)
        bad = []
        for i in range(0, size, window):
            start, end = max(i, -offset), min(i + window, size, size - offset)
            if end - start < window // 2:
                break
            a = x[start + offset:end + offset]
            b = y[start:end]
            level, target = rms(a), rms(b)
            dot = sum(s * t for s, t in zip(a, b))
            if not (0 < 0.8 * target <= level <= 1.25 * target and dot >= 0.95 * len(a) * level * target):
                bad.append(i / RATE)
        print(f"  {label} RMS {rms(x):.1f} (reference {rms(y):.1f}), peak {max(map(abs, x))}")
        if bad:
            errors.append(f"{label} signal mismatch in {len(bad)} windows, first at {bad[0]:.1f}s")


def psnr(path, reference):
    graph = ("[0:v:0]settb=AVTB,setpts=PTS-STARTPTS,format=yuv420p[out];"
             "[1:v:0]settb=AVTB,setpts=PTS-STARTPTS,format=yuv420p[ref];"
             "[out][ref]psnr=shortest=1")
    result = run(binary("ffmpeg"), "-nostdin", "-hide_banner", "-nostats", "-xerror", "-i", path,
                 "-i", reference, "-filter_complex", graph, "-an", "-f", "null", "-")
    match = re.search(rb"PSNR .*?average:([\d.]+|inf)", result.stderr)
    if not match:
        raise ValueError("no PSNR summary from FFmpeg")
    print(f"  average PSNR {match.group(1).decode()} dB")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", "-r", type=Path, required=True, help="fixture source MP4")
    parser.add_argument("outputs", type=Path, nargs="+")
    parser.add_argument("--psnr", action="store_true", help="report video PSNR (informational only)")
    args = parser.parse_args()
    try:
        reference = read_audio(args.reference)
    except (OSError, ValueError) as exc:
        parser.error(f"reference: {exc}")
    failed = False
    for path in args.outputs:
        print(f"{path}:")
        errors = []
        checks = [(check_format, errors), (check_frames, errors), (check_audio, reference, errors)]
        if args.psnr:
            checks.append((psnr, args.reference))
        for check, *params in checks:
            try:
                check(path, *params)
            except (OSError, ValueError, KeyError, ZeroDivisionError) as exc:
                errors.append(f"{check.__name__}: {exc}")
        if errors:
            failed = True
            print("  FAIL: " + "\n  ".join(errors))
        else:
            print("  PASS")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
