//! After `editor_compare::prepare_projects` with scripts/bench/fixture.py's source:
//! `cargo test --release --test perf_monitor -- --ignored --nocapture`
//! Times Studio command through verified monitor delivery, not GUI presentation.

use shotcut::{
    media::Toolchain,
    render::PreviewFrame,
    studio::{Selection, Studio},
};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

// Fixed draw (System.Random(22), 120..580) for comparable runs. Right crosses frame 420.
const SEEKS: [i64; 12] = [221, 245, 187, 236, 183, 480, 471, 340, 441, 297, 349, 415];
const CUT: i64 = 315;
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open,
    Seek,
    Right,
    Position,
    Split,
    Undo,
    Play,
}

// fixture.py encodes the frame number in ten black/white boxes, LSB on the left.
fn frame_number(image: &PreviewFrame) -> Result<i64, String> {
    let (w, h) = (image.width as usize, image.height as usize);
    let size = w.checked_mul(h).and_then(|n| n.checked_mul(4));
    if w < 10 || h == 0 || size != Some(image.rgba.len()) {
        return Err(format!("invalid {w}x{h} RGBA preview"));
    }
    let mut frame = 0;
    for bit in 0..10 {
        let x = (2 * bit + 1) * w / 20;
        let offset = 4 * (h / 2 * w + x);
        match &image.rgba[offset..offset + 3] {
            [0..=48, 0..=48, 0..=48] => {}
            [208..=255, 208..=255, 208..=255] => frame |= 1 << bit,
            rgb => return Err(format!("ambiguous box {bit}: {rgb:?}")),
        }
    }
    Ok(frame)
}

fn clips(s: &Studio) -> usize {
    s.project.tracks.first().map_or(0, |t| t.clips.len())
}

fn await_frame(
    s: &mut Studio,
    action: Action,
    target: i64,
    mut revision: u64,
    start: Instant,
) -> Result<i64, String> {
    loop {
        s.poll();
        if s.status.starts_with("Error") {
            // A successful seek doesn't reset an earlier preview error.
            return Err(std::mem::take(&mut s.status));
        }
        if start.elapsed() >= TIMEOUT {
            return Err(format!("timeout: {} (playhead={})", s.status, s.playhead));
        }
        if !s.missing.is_empty() {
            return Err(format!("missing media: {:?}", s.missing));
        }
        if action == Action::Play && !s.playing {
            return Err(format!("playback stopped: {}", s.status));
        }
        if s.preview_revision != revision {
            revision = s.preview_revision;
            if let Some(image) = &s.preview {
                let frame = frame_number(image)?;
                if action == Action::Play {
                    // A duplicate of the paused image or a clock tick isn't motion.
                    if target < frame && frame <= s.playhead && frame < 600 {
                        return Ok(frame);
                    }
                    if frame != target {
                        return Err(format!("frame={frame} playhead={}", s.playhead));
                    }
                } else if frame == target && s.playhead == target {
                    return Ok(frame);
                } else {
                    return Err(format!("frame={frame} playhead={}", s.playhead));
                }
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn measure(s: &mut Studio, action: Action, target: i64) -> Option<f64> {
    let revision = s.preview_revision;
    let start = Instant::now();
    match action {
        Action::Open => s.open(s.base_dir.join("rush-20.json")),
        Action::Seek | Action::Position => s.seek(target),
        Action::Right => s.seek(s.playhead.saturating_add(1)),
        Action::Split => s.split_selected(),
        Action::Undo => s.undo(),
        Action::Play => s.toggle_playback(),
    }
    let command_ms = start.elapsed().as_secs_f64() * 1000.0;
    let result = match action {
        Action::Split if clips(s) != 21 => Err(format!("expected 21 clips: {}", s.status)),
        Action::Undo if clips(s) != 20 => Err(format!("expected 20 clips: {}", s.status)),
        _ => await_frame(s, action, target, revision, start),
    };
    let total_ms = start.elapsed().as_secs_f64() * 1000.0;
    let count = clips(s);
    let audio = s.audio_available;
    if action == Action::Play {
        s.stop_playback();
    }
    let row = format!(
        "{action:?} target={target} clips={count} command_ms={command_ms:.3} total_ms={total_ms:.3}"
    );
    match result {
        Ok(frame) => {
            println!("{row} frame={frame} audio={audio}");
            Some(total_ms)
        }
        Err(error) => {
            println!("{row} ERROR {error}");
            None
        }
    }
}

fn series(s: &mut Studio, action: Action, targets: impl IntoIterator<Item = i64>) {
    let mut times = Vec::new();
    let mut trials = 0;
    for target in targets {
        trials += 1;
        // Don't include the positioning seek in Play startup or accidentally time Resume.
        if action == Action::Play {
            let _ = measure(s, Action::Position, target);
            if s.playhead != target {
                println!("Play target={target} ERROR positioning failed");
                continue;
            }
        }
        if let Some(ms) = measure(s, action, target) {
            times.push(ms);
        }
    }
    times.sort_by(f64::total_cmp);
    let n = times.len();
    if n == 0 {
        println!("{action:?} ok=0/{trials}");
    } else {
        let median = (times[(n - 1) / 2] + times[n / 2]) / 2.0;
        let p95 = times[(95 * n).div_ceil(100) - 1];
        println!("{action:?} ok={n}/{trials} median_ms={median:.3} p95_ms={p95:.3}");
    }
}

fn edit(s: &mut Studio) {
    let _ = measure(s, Action::Position, CUT);
    let selection = s.project.tracks.first().and_then(|track| {
        let clip = track
            .clips
            .iter()
            .find(|c| c.start.0 < CUT && c.end().is_ok_and(|end| CUT < end.0))?;
        Some(Selection {
            track: track.id.clone(),
            clip: clip.id.clone(),
        })
    });
    if clips(s) != 20 || s.playhead != CUT || selection.is_none() {
        println!("Split/Undo ERROR expected 20 clips and a clip spanning {CUT}");
        return;
    }
    s.select(selection);
    let _ = measure(s, Action::Split, CUT);
    // Restore the document even if the split's monitor refresh failed.
    if clips(s) == 21 {
        let _ = measure(s, Action::Undo, CUT);
    } else {
        println!("Undo ERROR no verified split to undo");
    }
}

#[test]
#[ignore = "requires target/compare/rush-20.json, marked source.mp4 and FFmpeg tools"]
fn monitor_latency() {
    let start = Instant::now();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/compare");
    let tools = match Toolchain::discover() {
        Ok(tools) => tools,
        Err(error) => {
            println!("Setup ERROR {error}");
            return;
        }
    };
    let mut s = Studio::new(Some(tools), dir);
    let _ = measure(&mut s, Action::Open, 0);
    if s.document_path.is_none() || !s.missing.is_empty() || clips(&s) != 20 {
        println!("Setup ERROR expected the generated 20-clip project with media");
        return;
    }
    series(&mut s, Action::Seek, SEEKS);
    let from = s.playhead;
    series(&mut s, Action::Right, from + 1..=from + 12);
    edit(&mut s);
    series(&mut s, Action::Play, [153, 387, 516]);
    let wall_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("Studio wall_ms={wall_ms:.3}");
}
