//! Seek, split/undo and latest-request monitor benchmark for an arbitrary video.
//! This measures Studio delivery, excluding texture upload and screen presentation.
//! It never starts an export or changes export settings or source media.
//!
//! Compile against each candidate's release library, then run the same arguments.
//! monitor-edits.exe SOURCE [--fps 30/1] [--trials 3] [--timeout-ms 10000]
use shotcut::{
    media::{self, CancelToken, Toolchain},
    studio::{Selection, Studio},
    timeline::{AssetId, Clip, Effects, Frame, Project, Rate, SourceFrame},
};
use std::{
    env,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

struct Options {
    source: PathBuf,
    fps: Option<Rate>,
    trials: usize,
    timeout: Duration,
}

fn options() -> Options {
    let mut args = env::args_os().skip(1);
    let source = std::path::absolute(args.next().expect("source video path")).unwrap();
    let mut result = Options {
        source,
        fps: None,
        trials: 3,
        timeout: Duration::from_secs(10),
    };
    while let Some(key) = args.next() {
        let value = args.next().expect("option value").into_string().unwrap();
        match key.to_str().unwrap() {
            "--fps" => {
                let (num, den) = value.split_once('/').expect("FPS as numerator/denominator");
                result.fps = Some(Rate::new(num.parse().unwrap(), den.parse().unwrap()).unwrap());
            }
            "--trials" => result.trials = value.parse().unwrap(),
            "--timeout-ms" => result.timeout = Duration::from_millis(value.parse().unwrap()),
            _ => panic!("unknown option {}", key.to_string_lossy()),
        }
    }
    assert!(result.trials > 0 && !result.timeout.is_zero());
    result
}

fn quoted(text: &str) -> String {
    format!(
        "\"{}\"",
        text.replace('\"', "\"\"").replace(['\r', '\n'], " ")
    )
}

#[derive(Clone, Copy)]
struct Image {
    width: u32,
    height: u32,
    fingerprint: u64,
}

fn image(studio: &Studio) -> Option<Image> {
    let image = studio.preview.as_ref()?;
    if image.rgba.len() != image.width as usize * image.height as usize * 4 {
        return None;
    }
    // A non-cryptographic checksum only detects changed benchmark pictures.
    let fingerprint = image.rgba.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    Some(Image {
        width: image.width,
        height: image.height,
        fingerprint,
    })
}

fn await_image(
    studio: &mut Studio,
    revision: u64,
    start: Instant,
    timeout: Duration,
) -> Result<f64, String> {
    loop {
        studio.poll();
        if studio.preview_revision != revision && studio.preview.is_some() {
            return Ok(start.elapsed().as_secs_f64() * 1000.);
        }
        if studio.status.starts_with("Error") || start.elapsed() >= timeout {
            return Err(studio.status.clone());
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn measure(
    studio: &mut Studio,
    trial: usize,
    action: &str,
    target: i64,
    timeout: Duration,
    operation: impl FnOnce(&mut Studio),
    expected: Option<Image>,
) -> Option<Image> {
    studio.poll();
    let revision = studio.preview_revision;
    let start = Instant::now();
    operation(studio);
    let command_ms = start.elapsed().as_secs_f64() * 1000.;
    let result = await_image(studio, revision, start, timeout);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
    let picture = result.as_ref().ok().and_then(|_| image(studio));
    let same = match (expected, picture) {
        (Some(a), Some(b)) => {
            Some(a.width == b.width && a.height == b.height && a.fingerprint == b.fingerprint)
        }
        _ => None,
    };
    let ok = result.is_ok() && picture.is_some() && same != Some(false);
    println!(
        "{trial},{action},{target},{command_ms:.3},{elapsed_ms:.3},{},{},{},{},{},{}",
        picture.map_or(0, |p| p.width),
        picture.map_or(0, |p| p.height),
        ok,
        same.map_or(String::new(), |v| v.to_string()),
        studio.project.tracks[0].clips.len(),
        quoted(result.err().as_deref().unwrap_or(&studio.status)),
    );
    picture
}

fn main() {
    let opts = options();
    let tools = Toolchain::discover().unwrap();
    let mut asset = media::probe_asset(&opts.source, &tools, &CancelToken::default()).unwrap();
    let video = asset.video.as_ref().expect("source must have video");
    let fps = opts.fps.unwrap_or(video.frame_rate);
    let duration = asset.duration_at(fps).unwrap().0;
    assert!(duration >= 120, "use at least 120 project frames");
    eprintln!(
        "source={} native={}x{} source_fps={}/{} project_fps={}/{} frames={} scope=studio_delivery export=untouched",
        opts.source.display(),
        video.width,
        video.height,
        video.frame_rate.num,
        video.frame_rate.den,
        fps.num,
        fps.den,
        duration,
    );
    asset.path = opts.source.file_name().unwrap().into();
    let id = AssetId::new("source").unwrap();
    let mut project = Project::default();
    project.profile.frame_rate = fps;
    project.assets.insert(id.clone(), asset);
    for i in 0..20 {
        let start = duration * i / 20;
        let end = duration * (i + 1) / 20;
        project.tracks[0].clips.push(Clip {
            id: format!("cut{i}"),
            asset_id: id.clone(),
            start: Frame(start),
            in_frame: SourceFrame::integer(start),
            out_frame: SourceFrame::integer(end),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(end - start)),
        });
    }
    let targets = [
        0,
        duration / 4,
        duration * 3 / 4,
        duration / 2,
        duration - 3,
        duration / 12,
    ];
    println!(
        "trial,action,target,command_ms,delivery_ms,width,height,ok,same_picture,clip_count,status"
    );
    for trial in 1..=opts.trials {
        let mut studio = Studio::new(Some(tools.clone()), opts.source.parent().unwrap().into());
        studio.project = project.clone();
        studio.enable_preroll();
        for target in targets {
            measure(
                &mut studio,
                trial,
                "seek",
                target,
                opts.timeout,
                |s| s.seek_preview(target),
                None,
            );
        }
        // The first six-second cut contains this target in the 120-second fixture.
        let cut = duration / 40;
        let before = measure(
            &mut studio,
            trial,
            "position_split",
            cut,
            opts.timeout,
            |s| s.seek_preview(cut),
            None,
        );
        studio.select(Some(Selection {
            track: studio.project.tracks[0].id.clone(),
            clip: "cut0".into(),
        }));
        let original = studio.project.clone();
        measure(
            &mut studio,
            trial,
            "split",
            cut,
            opts.timeout,
            Studio::split_selected,
            before,
        );
        assert_eq!(
            studio.project.tracks[0].clips.len(),
            21,
            "split did not edit project"
        );
        assert_eq!(studio.project.duration().unwrap().0, duration);
        measure(
            &mut studio,
            trial,
            "undo",
            cut,
            opts.timeout,
            Studio::undo,
            before,
        );
        assert_eq!(studio.project, original, "undo changed project contents");
        // Every seek replaces the previous request. Polling admits whatever frame
        // became available during the gesture, with a fixed eight-millisecond gap.
        let start = Instant::now();
        let mut updates = 0;
        let mut last = studio.preview_revision;
        for i in 0..24 {
            let target = duration / 5 + i * (duration / 80).max(1);
            studio.seek_preview(target.min(duration - 2));
            let tick = Instant::now();
            while tick.elapsed() < Duration::from_millis(8) {
                studio.poll();
                if studio.preview_revision != last {
                    updates += 1;
                    last = studio.preview_revision;
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
        eprintln!(
            "trial={trial} rapid_requests=24 updates={updates} gesture_ms={:.3}",
            start.elapsed().as_secs_f64() * 1000.
        );
        let release = duration * 7 / 8;
        measure(
            &mut studio,
            trial,
            "rapid_release",
            release,
            opts.timeout,
            |s| s.seek(release),
            None,
        );
        assert_eq!(
            studio.project, original,
            "monitor requests changed document"
        );
    }
}
