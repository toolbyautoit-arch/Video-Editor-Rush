# Windows editor comparison

From the repository root in PowerShell, use stable Rust (MSVC), Python 3.11+ with `pywin32` and `Pillow`, FFmpeg with libx264/AAC, ffprobe, and Shotcut. Put FFmpeg and ffprobe on `PATH`, or set `FFMPEG_PATH` and `FFPROBE_PATH` to the executables. Set `SHOTCUT_DIR` to the folder containing Shotcut and melt if not installed under `%ProgramFiles%\Shotcut`. Use absolute paths for the Rust tools. Record revisions, versions, GPU/driver, DPI and zoom alongside results.

## Prepare once

Use a fresh `target/compare` (ignored). Archive earlier runs first: source/Shotcut generation replaces files, while Rush refuses to overwrite projects and settings.

```powershell
python -B scripts/bench/fixture.py
python -B scripts/bench/shotcut_project.py
cargo test --release --locked --test editor_compare prepare_projects -- --ignored --exact --nocapture
cargo build --release --locked --bin shotcut
```

The fixture verifies 600 frame markers (1080p30, 20 s). GUI, Play and Drag use `rush-20.json` and `timeline.mlt` (20 contiguous clips). Edit requires `rush-single.json` or `single.mlt` (one continuous clip). `after` opens `target/release/shotcut.exe` (Rush). For `before`, copy the **baseline** release executable to `target/compare/before.exe` before rebuilding the candidate.

## Foreground measurements

Use only disposable projects on an unlocked desktop. The runner sends keyboard/mouse input, captures the monitor and closes its editor, discarding unsaved changes. Do not interact during runs. Keep screenshots private.

```powershell
python -B scripts/bench/session.py after
python -B scripts/bench/session.py shotcut
```

Inspect `target/compare/<app>.png` before scripting. Use **physical** pixels, not the resized 1440×810 PNG. `--display` is picture left, marker-band center Y, picture width (exclude padding); `--ruler` is timeline zero X, pixels/second, ruler Y. Recalibrate after layout or zoom changes. Example 1920×1080 values:

| Editor | display | ruler |
|---|---|---|
| Rush | `458 405 965` | `156 54 788` |
| Shotcut | `547 378 966` | `165 30.3 820` |

### Matched scenarios

Each [scenario](scenarios/) starts with its exact PowerShell command in a `#` comment. Run it without the `#` from the repository root, one fresh session per file. `--script` and `--screenshot` are root-relative; `--project` is relative to `target/compare`. The runner substitutes the editor PID for `PID`. Archive `target/compare/final-*` before repeating a run.

```powershell
python -B scripts/bench/session.py after --script scripts/bench/scenarios/match-after-play.txt --screenshot target/compare/final-after-play.png
python -B scripts/bench/session.py shotcut --script scripts/bench/scenarios/match-shotcut-play.txt --screenshot target/compare/final-shotcut-play.png
```

- **Play (`*-play.txt`):** No seeks, steps or `--start`. Check `initial_frame=0`, `setup=[]` and visible color bars. Report `play[0]` (initial Play after load) separately from `play[1:3]` (resume attempts). Keep timeouts.
- **GUI control (`*-gui.txt`):** 12 seeks and 10 steps precede playback. `--start 1` requests a reset to one second before each play. These are **post-seek** starts, not initial Play or resumes.
- **Drag (`*-drag.txt`):** Three two-second passes on the same 20-clip layout as Play and GUI. Check updates while held separately from release accuracy.
- **Edit (`*-edit.txt`):** Always use the **single-clip** project for split/undo. Verify the click and measurement region against the timeline before running.

```powershell
python -B scripts/bench/session.py after --project rush-single.json --script scripts/bench/scenarios/match-after-edit.txt --screenshot target/compare/final-after-edit.png
python -B scripts/bench/session.py shotcut --project single.mlt --script scripts/bench/scenarios/match-shotcut-edit.txt --screenshot target/compare/final-shotcut-edit.png
```

For manual calibration, `python -B scripts/bench/launch.py after` waits for you to close the editor.

## Export

Requires NVIDIA NVENC (`h264_nvenc`) in both encoders, Shotcut's bundled MLT modules and cached Cargo dependencies. Keep `rush-settings.txt` from `prepare_projects` beside the media; the runner reuses its consumer options with `timeline.mlt`.

```powershell
python -B scripts/bench/render.py
# On the candidate checkout with the same fixtures/settings:
python -B scripts/bench/render.py --after
```

The first command alternates three Rush/melt pairs; `--after` runs three Rush trials only. Both test the **current checkout**, not `before.exe`. Outputs, logs and `render-{before,after}.json` stay in `target/compare`. Timing scopes differ: Studio export vs. melt process wall time. Validation runs separately; check exit status and validation before interpreting results.

## Native MP4 benchmark on Windows

This separate test uses a 120-second MP4 with 3,600 frames at 30 fps, 8-bit 4:2:0 video and stereo AAC. The single video track has 20 consecutive six-second cuts. Rush measures the Studio export call through completed publication. Shotcut measures its installed melt process with D3D11VA requested, four MLT processing threads, H.264 NVENC p5 and either HQ / QP 18 or lossless / QP 0. The project profile includes the measured source pixel aspect. The monitor test measures a seek through delivery to Studio, excluding the screen refresh. Each process starts fresh. Run one at a time and keep the individual timings.

Run the following from an x64 Visual Studio developer PowerShell with Rust available. Set the two input variables to your local paths. Use a fresh output directory for every repeat. The verification step decodes every picture and stores individual hashes in the report directory. It checks the expected frame order, including the optional rearranged export. The AAC hash covers compressed packet data. Edited audio is expected to change.


```powershell
$source = 'D:\media\source.mp4'
$env:SHOTCUT_DIR = 'D:\Program Files\Shotcut'
cargo build --release --locked --lib
$native = Get-ChildItem "$HOME\.cargo\registry\src\*\windows_x86_64_msvc-0.52.6\lib" -Directory | Select-Object -First 1
rustc --edition 2024 -O scripts/bench/native_export.rs --extern shotcut=target/release/libshotcut.rlib -L dependency=target/release/deps -L "native=$($native.FullName)" -o target/native-export.exe
$dest = (New-Item -ItemType Directory -Path target/native-run-1).FullName
./target/native-export.exe $source monitor
./target/native-export.exe $source high "$dest\high.mp4"
./target/native-export.exe $source lossless "$dest\lossless.mp4"
./target/native-export.exe $source reorder "$dest\reordered.mp4"
python -B scripts/bench/native_mlt.py $source high "$dest\mlt-high"
python -B scripts/bench/native_mlt.py $source lossless "$dest\mlt-lossless"
python -B scripts/bench/native_check.py $source "$dest\lossless.mp4" --reordered "$dest\reordered.mp4" --report "$dest\verification"
```

## Monitor seeks and edits on an arbitrary video

`monitor_edits.rs` builds a 20-cut project from a probed local video. It measures Studio command-to-preview delivery with preroll enabled, covering six seeks, positioning before a split, split, undo, and release after 24 rapid seeks. The source should cover at least 120 project frames. `--fps` selects the project frame rate. Omitting it uses the source frame rate. `--trials` defaults to three and `--timeout-ms` defaults to 10000.

Compile the harness against the release library for each version being compared. Preserve each compiled benchmark executable before rebuilding another version. Run the same source and arguments sequentially. The CSV contains command and delivery times, dimensions, success status and picture equality across split/undo. The metadata log records the number of received intermediate pictures during the rapid requests. Check every `ok` field and keep timeouts and failures in the results.

Run from an x64 Visual Studio developer PowerShell with Rust and FFmpeg tools available. Use a fresh result directory and replace the sample source path with your local video.

```powershell
$source = 'D:\media\source.mp4'
$env:SHOTCUT_DIR = 'D:\Program Files\Shotcut'
cargo build --release --locked --lib
$native = Get-ChildItem "$HOME\.cargo\registry\src\*\windows_x86_64_msvc-0.52.6\lib" -Directory | Select-Object -First 1
$run = (New-Item -ItemType Directory -Path target/monitor-run-1).FullName
rustc --edition 2024 -O scripts/bench/monitor_edits.rs --extern shotcut=target/release/libshotcut.rlib -L dependency=target/release/deps -L "native=$($native.FullName)" -o "$run\monitor-edits.exe"
& "$run\monitor-edits.exe" $source --fps 30/1 --trials 3 > "$run\rush.csv" 2> "$run\rush-meta.log"
python -B scripts/bench/mlt_monitor.py $source --fps 30/1 --trials 3 --output "$run\mlt.csv" 2> "$run\mlt-meta.log"
```

`mlt_monitor.py` loads the installed Shotcut `libmlt-7.dll` through Python ctypes on Windows. It requests D3D11VA, opens a persistent paused producer per trial, and retrieves RGBA 480 × 270 with bilinear scaling. The profile is 1280 × 720 at `--fps`, which defaults to 30/1. The source frame count and duration come from ffprobe. The returned project frame position and image dimensions are checked on every request. The output CSV, its `.json` metadata and its `-assets` directory must all be absent before the run.

Both harnesses exclude GUI texture upload and screen presentation. MLT measures image delivery including a copy into Python-owned memory. Its rows named `position_split` and `rapid_release` only seek to matching target positions. It does not execute split, undo or a rapid-drag gesture. Shotcut's GUI additionally uses consumer keyframe scrubbing and a 150 ms settle timer, which this producer-only harness does not model. Hardware decode is requested without independent verification of driver use. MLT pixels are not compared against a reference decode.

Keep the measured preview sizes alongside the timings. Rush can return a lower-resolution monitor proxy while a baseline uses the full project canvas. These scripts never export video or change export settings, so their timings support preview claims only.

## Speed edits, encoder readiness and resource use

[The v0.2.8 report](../../docs/benchmarks/2026-12-31-speed.md) records the measured scopes and limitations. `speed.rs` builds a single-source 1280 × 720 project at 30 fps and measures Studio delivery after applying 2×, or exports at source resolution. Export modes are `normal`, `double`, `lossless`, `cuts`, `gap` and `zoom`. All use H.264 NVENC. `lossless` and `cuts` use QP 0, while the other modes use High / QP 18. `cuts` and `gap` require 3,600 project frames. `zoom` uses the first 300 source frames at 2× with centered 200% scaling.

Use an x64 Visual Studio developer PowerShell with Rust, Python 3.11+, `psutil`, a compatible NVIDIA GPU and `nvidia-smi` available. Point the FFmpeg variables at a build with NVENC and CUDA support. The example uses a fresh Cargo output directory so the two Rust harnesses link against the same dependencies. Replace the source and existing Rush project paths with local files. The readiness project must have one video source on the timeline.

```powershell
$source = 'D:\media\source.mp4'
$project = 'D:\media\rush-project.json'
$env:FFMPEG_PATH = (Resolve-Path 'tools\ffmpeg\bin\ffmpeg.exe').Path
$env:FFPROBE_PATH = (Resolve-Path 'tools\ffmpeg\bin\ffprobe.exe').Path
$env:CARGO_MANIFEST_DIR = (Get-Location).Path
$benchRun = (New-Item -ItemType Directory -Path ('target\speed-' + [guid]::NewGuid())).FullName
cargo build --release --locked --lib --target-dir "$benchRun\cargo"
$benchRelease = Join-Path $benchRun 'cargo\release'
$benchDeps = Join-Path $benchRelease 'deps'
$benchLibrary = Join-Path $benchRelease 'libshotcut.rlib'
$benchEframe = (Get-ChildItem "$benchDeps\libeframe-*.rlib" | Select-Object -First 1).FullName
$benchNative = Get-ChildItem "$HOME\.cargo\registry\src\*\windows_x86_64_msvc-0.52.6\lib" -Directory | Select-Object -First 1
rustc --edition 2024 -O scripts/bench/speed.rs --extern "shotcut=$benchLibrary" -L "dependency=$benchDeps" -L "native=$($benchNative.FullName)" -o "$benchRun\speed.exe"
rustc --edition 2024 -O scripts/bench/encoder_ready.rs --extern "shotcut=$benchLibrary" --extern "eframe=$benchEframe" -L "dependency=$benchDeps" -L "native=$($benchNative.FullName)" -o "$benchRun\encoder-ready.exe"
& "$benchRun\speed.exe" $source monitor 900 > "$benchRun\monitor.log"
python -B scripts/bench/export_load.py "$benchRun\speed.exe" $source normal "$benchRun\normal.mp4"
python -B scripts/bench/export_load.py "$benchRun\speed.exe" $source double "$benchRun\double.mp4"
& "$benchRun\encoder-ready.exe" $project 3000 2 > "$benchRun\encoder-ready.csv"
```

Keep both compiler exit codes and the harness exit codes. For comparisons, compile the same harness sources against each revision's release library and matching dependencies. Preserve both executables. Alternate their order across at least three fresh process pairs, using identical media, project settings and arguments. Run each export sequentially with an unused output name. A normal export retains 1×, while a double export produces half the source duration. The monitor argument is a zero-based project frame before the speed edit and must leave at least 12 frames before the new end.

`export_load.py` writes a CSV beside each MP4 and prints the export duration and first positive progress. CPU covers the benchmark and its children, normalized to the logical processor count. GPU encoder and decoder percentages cover device zero as a whole. Its clock starts when the harness prints `start`, after media preparation. Preserve every sample and report per-trial statistics with their aggregation method.

`encoder_ready.rs` accepts `PROJECT.json [idle-ms=3000] [opens=3]`. Each CSV row measures one Export opening through successful H.264 and HEVC NVIDIA selections, then completion of runtime encoder checks. It cancels each draft. Use separate immediate and three-second-idle process pairs. Report the first opening separately from later openings, retaining slow first-open observations. These measurements use headless egui events and exclude native window presentation.

Verify selected source pictures separately from timing. The following requires a 120-second, 3,600-frame, 30 fps YUV 4:2:0 source with AAC audio. The verifier refuses an existing report directory and decodes all pictures. The single-clip 2× result must match every other source frame. The twenty-cut result follows each cut's source range and rounding.

```powershell
& "$benchRun\speed.exe" $source lossless "$benchRun\lossless.mp4"
& "$benchRun\speed.exe" $source cuts "$benchRun\cuts.mp4"
python -B scripts/bench/native_check.py $source --double "$benchRun\lossless.mp4" --double-cuts "$benchRun\cuts.mp4" --report "$benchRun\verification"
```

Check the verifier exit code and `results.json` for complete picture equality, timestamp grid, geometry, frame rate and edited audio duration. A successful lossless verification applies to those outputs. High and Zoom use lossy encoding, and Zoom also changes the picture.
