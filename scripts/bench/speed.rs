//! Studio latency and optional native export for a single retimed clip.
use shotcut::{
    media::{self, CancelToken, Toolchain},
    render::timeline::{EncodingBackend, ExportQuality, ExportResolution, ExportSettings},
    studio::{JobState, Studio},
    timeline::{AssetId, Clip, Edit, Effects, Frame, Project, Rate, SourceFrame},
};
use std::{
    env, thread,
    time::{Duration, Instant},
};

fn until(s: &mut Studio, start: Instant, done: impl Fn(&Studio) -> bool) -> f64 {
    loop {
        s.poll();
        assert!(
            start.elapsed().as_secs() < 600 && !s.status.starts_with("Error"),
            "{}",
            s.status
        );
        if done(s) {
            return start.elapsed().as_secs_f64() * 1000.;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn main() {
    let mut args = env::args_os().skip(1);
    let path = std::path::absolute(args.next().expect("source file")).unwrap();
    let mode = args.next().unwrap().into_string().unwrap();
    let tools = Toolchain::discover().unwrap();
    let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
    let video = asset.video.as_ref().unwrap();
    let (w, h) = (video.width, video.height);
    asset.path = path.file_name().unwrap().into();
    let mut p = Project::default();
    let n = asset.duration_at(p.profile.frame_rate).unwrap().0;
    let id = AssetId::new("source").unwrap();
    p.assets.insert(id.clone(), asset);
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id.clone(),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(n),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(n)),
    });
    let mut studio = Studio::new(Some(tools), path.parent().unwrap().into());
    studio.project = p;
    studio.enable_preroll();
    let speed = Edit::SetSpeed {
        clip: "clip".into(),
        speed: Rate::new(2, 1).unwrap(),
        ripple: true,
    };
    if mode == "monitor" {
        let at = args
            .next()
            .map(|v| v.to_str().unwrap().parse().unwrap())
            .unwrap_or(n / 4);
        assert!((0..n / 2 - 12).contains(&at));
        studio.seek_preview(at);
        until(&mut studio, Instant::now(), |s| s.preview.is_some());
        let rev = studio.preview_revision;
        let t = Instant::now();
        studio.edit(speed);
        let still = until(&mut studio, t, |s| {
            s.preview_revision != rev && s.preview.is_some()
        });
        let img = studio.preview.as_ref().unwrap();
        let size = (img.width, img.height);
        let rev = studio.preview_revision;
        let t = Instant::now();
        studio.toggle_playback();
        let first = until(&mut studio, t, |s| {
            s.preview_revision != rev && s.preview.is_some()
        });
        let moved = until(&mut studio, t, |s| {
            s.playhead > at && s.preview_revision.wrapping_sub(rev) >= 2
        });
        let tenth = until(&mut studio, t, |s| {
            s.playhead >= at + 9 && s.preview_revision.wrapping_sub(rev) >= 10
        });
        let frame = studio.preview.as_ref().unwrap();
        println!(
            "at={at} preview={size:?} still_ms={still:.3} play_ms={first:.3} moving_ms={moved:.3} tenth_ms={tenth:.3} play={}x{} audio={}",
            frame.width, frame.height, studio.audio_available
        );
        studio.stop_playback();
        return;
    }
    let dest = std::path::absolute(args.next().expect("unused MP4 path")).unwrap();
    assert!(!dest.exists());
    if mode == "zoom" {
        let c = &mut studio.project.tracks[0].clips[0];
        c.out_frame = SourceFrame::integer(n.min(300));
        c.effects.scale.value = 2_000_000;
        c.speed = Rate::new(2, 1).unwrap();
        studio.seek_preview(0);
        until(&mut studio, Instant::now(), |s| s.preview.is_some());
    } else if mode == "normal" {
        studio.seek_preview(0);
        until(&mut studio, Instant::now(), |s| s.preview.is_some());
    } else if mode == "gap" || mode == "cuts" {
        assert_eq!(n, 3600);
        let clips = &mut studio.project.tracks[0].clips;
        let source = clips.pop().unwrap();
        let mut start = 0;
        let cuts = if mode == "gap" { 2 } else { 20 };
        for i in 0..cuts {
            let len = if i % 2 == 0 { 181 } else { 179 };
            let from = i * 180 + i % 2;
            let mut clip = source.clone();
            clip.id = format!("cut{i}");
            clip.start = Frame(start);
            clip.in_frame = SourceFrame::integer(from);
            clip.out_frame = SourceFrame::integer(from + len);
            clip.speed = Rate::new(if mode == "gap" && i == 1 { 1 } else { 2 }, 1).unwrap();
            start += if mode == "gap" {
                len
            } else {
                clip.duration().unwrap().0
            };
            clips.push(clip);
        }
        studio.seek_preview(0);
        until(&mut studio, Instant::now(), |s| s.preview.is_some());
    } else {
        assert!(matches!(mode.as_str(), "double" | "lossless"));
        studio.edit(speed);
        until(&mut studio, Instant::now(), |s| s.preview.is_some());
        assert_eq!(studio.project.duration().unwrap().0, (n + 1) / 2);
    }
    let settings = ExportSettings {
        backend: EncodingBackend::Nvenc,
        quality: if mode == "lossless" || mode == "cuts" {
            ExportQuality::Lossless
        } else {
            ExportQuality::High
        },
        ..Default::default()
    };
    println!("start {mode} {w}x{h}");
    let t = Instant::now();
    studio.export_with_resolution(dest, settings, ExportResolution::Source(id));
    let progress = until(&mut studio, t, |s| s.export_progress > 0.0 || !s.exporting);
    let elapsed = until(&mut studio, t, |s| !s.exporting);
    assert_eq!(studio.jobs.last().unwrap().state, JobState::Completed);
    println!("progress_ms={progress:.3} elapsed_ms={elapsed:.3}");
}
