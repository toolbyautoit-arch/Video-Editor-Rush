"""Generate and verify the editor comparison fixture; run with Python 3."""

import os
import subprocess

from bench_paths import HERE, binary

SOURCE = HERE / "source.mp4"


def generate():
    filters = ["drawbox=x=0:y=450:w=1920:h=180:color=black:t=fill"]
    for bit in range(10):
        # The single quotes protect the comma in bitand from the filtergraph parser.
        filters.append(
            f"drawbox=x={bit * 192}:y=450:w=192:h=180:color=white:t=fill:"
            f"enable='bitand(n,{1 << bit})'"
        )
    subprocess.run([
        binary("ffmpeg"), "-hide_banner", "-nostdin", "-nostats", "-y",
        "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30:duration=20",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=20",
        "-vf", ",".join(filters), "-c:v", "libx264", "-preset", "veryfast",
        "-crf", "18", "-pix_fmt", "yuv420p", "-threads:v", "8",
        "-g", "60", "-keyint_min", "60", "-sc_threshold", "0", "-bf", "3",
        "-af", "volume=0.25", "-c:a", "aac", "-ar", "48000", "-ac", "2",
        "-b:a", "128k", str(SOURCE),
    ], check=True)


def verify():
    # Decode in presentation order and read the luma at each box center.
    rows = subprocess.check_output([
        binary("ffmpeg"), "-nostdin", "-v", "error", "-xerror", "-i", str(SOURCE),
        "-map", "0:v:0", "-vf", "crop=1920:2:0:540,extractplanes=y",
        "-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1",
    ])
    stride = 1920 * 2
    if len(rows) != 600 * stride:
        raise ValueError(f"Expected 600 decoded frames, got {len(rows) / stride}")
    for n in range(600):
        start = n * stride
        samples = rows[start + 96:start + 1920:192]
        bits = ''.join('1' if y > 128 else '0' for y in samples)
        if int(bits[::-1], 2) != n or any(48 < y < 208 for y in samples):
            raise ValueError(f"Bad marker at frame {n}: {list(samples)}")
        if n in (0, 1, 301, 599):
            print(f"Frame {n:3}: {bits} (LSB first), luma {list(samples)}")
    print(f"Verified all 600 frames: {SOURCE}")


if __name__ == "__main__":
    SOURCE.parent.mkdir(parents=True, exist_ok=True)
    os.environ["TEMP"] = os.environ["TMP"] = str(HERE)
    generate()
    verify()
