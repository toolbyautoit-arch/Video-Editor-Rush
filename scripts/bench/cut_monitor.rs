//! Build as in scripts/bench/README.md, replacing monitor_edits.rs with cut_monitor.rs.
//! Usage: cut-monitor.exe SOURCE [neutral|grayscale] [TRIALS] [LEFT RIGHT]
//! Records first Studio picture after each action, excluding GPU upload and display.
//! No media, project or export settings are written.
use shotcut::{
    media::{self, CancelToken, Toolchain},
    studio::{Selection, Studio},
    timeline::{AssetId, Clip, Effects, Frame, Project, Rate, SourceFrame},
};
use std::{
    env, thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Image {
    width: u32,
    height: u32,
    checksum: u64,
}

fn measure(
    s: &mut Studio,
    trial: usize,
    action: &str,
    target: i64,
    command: impl FnOnce(&mut Studio),
    expected: Option<Image>,
) -> Image {
    s.poll();
    let revision = s.preview_revision;
    let start = Instant::now();
    command(s);
    let command_ms = start.elapsed().as_secs_f64() * 1000.;
    let immediate = s.preview_revision != revision && s.preview.is_some();
    while s.preview_revision == revision || s.preview.is_none() {
        assert!(
            !s.status.starts_with("Error"),
            "{action} failed: {}",
            s.status
        );
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{action} timeout: {}",
            s.status
        );
        s.poll();
        if s.preview_revision == revision || s.preview.is_none() {
            thread::sleep(Duration::from_millis(1));
        }
    }
    let delivery_ms = start.elapsed().as_secs_f64() * 1000.;
    let frame = s.preview.as_ref().unwrap();
    assert_eq!(
        frame.rgba.len(),
        frame.width as usize * frame.height as usize * 4
    );
    let image = Image {
        width: frame.width,
        height: frame.height,
        checksum: frame.rgba.iter().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        }),
    };
    let same = expected.map(|reference| image == reference);
    println!(
        "{trial},{action},{target},{},{command_ms:.3},{delivery_ms:.3},{immediate},{},{},{:016x},{},{}",
        s.playhead,
        image.width,
        image.height,
        image.checksum,
        same.map_or(String::new(), |v| v.to_string()),
        s.project.tracks[0].clips.len()
    );
    assert_eq!(target, s.playhead, "{action} playhead");
    assert_ne!(same, Some(false), "{action} picture changed");
    image
}

fn select(s: &mut Studio, index: usize) {
    let track = &s.project.tracks[0];
    s.select(Some(Selection {
        track: track.id.clone(),
        clip: track.clips[index].id.clone(),
    }));
}

fn main() {
    let mut args = env::args_os().skip(1);
    let path = std::path::absolute(args.next().expect("source video path")).unwrap();
    let mode = args.next().unwrap_or_else(|| "neutral".into());
    assert!(mode == "neutral" || mode == "grayscale");
    let trials = args
        .next()
        .map_or(3, |n| n.to_str().unwrap().parse::<usize>().unwrap());
    assert!(trials > 0);
    let tools = Toolchain::discover().unwrap();
    let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
    let video = asset.video.as_ref().expect("video stream");
    let fps = Rate::new(30, 1).unwrap();
    let duration = asset.duration_at(fps).unwrap().0;
    assert!(duration >= 120, "use at least 120 project frames");
    eprintln!(
        "source={}x{} native_fps={}/{} project=1280x720@30 frames={duration} mode={} trials={trials}",
        video.width,
        video.height,
        video.frame_rate.num,
        video.frame_rate.den,
        mode.to_string_lossy()
    );
    asset.path = path.file_name().unwrap().into();
    let id = AssetId::new("source").unwrap();
    let mut project = Project::default();
    project.profile.frame_rate = fps;
    project.profile.width = 1280;
    project.profile.height = 720;
    project.assets.insert(id.clone(), asset);
    for i in 0..20 {
        let start = duration * i / 20;
        let end = duration * (i + 1) / 20;
        let mut effects = Effects::neutral(Frame(end - start));
        effects.grayscale = mode == "grayscale";
        project.tracks[0].clips.push(Clip {
            id: format!("cut{i}"),
            asset_id: id.clone(),
            start: Frame(start),
            in_frame: SourceFrame::integer(start),
            out_frame: SourceFrame::integer(end),
            speed: Rate::new(1, 1).unwrap(),
            effects,
        });
    }
    // Split one clip twice, remove the middle section with the playhead
    // on its first frame, then undo. The new right neighbor should display the
    // exact picture seen at the second cut, and undo restores the first.
    let (left, right) = if let Some(left) = args.next() {
        let right = args.next().expect("specify both cut positions");
        assert!(args.next().is_none());
        (
            left.to_str().unwrap().parse().unwrap(),
            right.to_str().unwrap().parse().unwrap(),
        )
    } else {
        (duration * 10 / 60, duration * 11 / 60)
    };
    assert!(left < right);
    let index = project.tracks[0]
        .clips
        .iter()
        .position(|c| c.start.0 < left && right < c.end().unwrap().0)
        .expect("cut positions must be inside the same clip");
    println!(
        "trial,action,target,playhead,command_ms,delivery_ms,immediate,width,height,checksum,same_as_expected,clip_count"
    );
    for trial in 1..=trials {
        let mut s = Studio::new(Some(tools.clone()), path.parent().unwrap().into());
        s.project = project.clone();
        s.enable_preroll();
        select(&mut s, index);
        let a = measure(&mut s, trial, "seek_left", left, |s| s.seek(left), None);
        measure(
            &mut s,
            trial,
            "split_left",
            left,
            Studio::split_selected,
            Some(a),
        );
        assert_eq!(s.project.tracks[0].clips.len(), 21);
        select(&mut s, index + 1);
        let b = measure(&mut s, trial, "seek_right", right, |s| s.seek(right), None);
        measure(
            &mut s,
            trial,
            "split_right",
            right,
            Studio::split_selected,
            Some(b),
        );
        assert_eq!(s.project.tracks[0].clips.len(), 22);
        let original = s.project.clone();
        select(&mut s, index + 1);
        measure(&mut s, trial, "back_left", left, |s| s.seek(left), Some(a));
        measure(
            &mut s,
            trial,
            "ripple",
            left,
            |s| s.delete_selected(true),
            Some(b),
        );
        assert_eq!(s.project.tracks[0].clips.len(), 21);
        assert_eq!(s.project.duration().unwrap().0, duration - (right - left));
        assert_eq!(s.project.tracks[0].clips[index + 1].start.0, left);
        assert_eq!(
            s.project.tracks[0].clips[index + 1].in_frame,
            SourceFrame::integer(right)
        );
        measure(&mut s, trial, "undo", left, Studio::undo, Some(a));
        assert_eq!(s.project, original);
        measure(&mut s, trial, "redo", left, Studio::redo, Some(b));
        drop(s);
        // Also exercise split while a seek is in flight and no still exists.
        let mut fresh = Studio::new(Some(tools.clone()), path.parent().unwrap().into());
        fresh.project = project.clone();
        fresh.enable_preroll();
        select(&mut fresh, index);
        fresh.seek(left);
        measure(
            &mut fresh,
            trial,
            "cold_split",
            left,
            Studio::split_selected,
            Some(a),
        );
        assert_eq!(fresh.project.tracks[0].clips.len(), 21);
    }
}
