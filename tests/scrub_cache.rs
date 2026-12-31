//! Studio's scrub worker must deliver the same pixels as a fresh one-frame render.
use shotcut::{
    media::{self, CancelToken, JobSpec, Toolchain},
    render::timeline,
    studio::Studio,
    timeline::{Edit, Frame, Profile, Rate, SourceFrame},
};
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        // On Windows a cancelled decoder may briefly retain the file after Studio drops.
        for _ in 0..50 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        eprintln!("could not remove {}", self.0.display());
    }
}

struct Fixture {
    studio: Studio,
    tools: Toolchain,
    _dir: Dir,
}

fn poll_until(studio: &mut Studio, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        studio.poll();
        assert!(!studio.status.starts_with("Error"), "{}", studio.status);
        if ready(studio) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timeout at frame {}: {}",
            studio.playhead,
            studio.status
        );
        thread::sleep(Duration::from_millis(1));
    }
}

impl Fixture {
    fn new(name: &str) -> Self {
        let tools = Toolchain::discover().expect("FFmpeg and ffprobe required");
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("scrub-cache-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let dir = Dir(path);
        let source = dir.0.join("gop.mp4");
        let mut job = JobSpec {
            executable: tools.ffmpeg.clone(),
            args: [
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=128x72:rate=30:duration=4",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "30",
                "-sc_threshold",
                "0",
                "-bf",
                "3",
            ]
            .into_iter()
            .map(Into::into)
            .collect(),
        };
        job.args.push(source.clone().into_os_string());
        media::run(&job, &CancelToken::default()).unwrap();

        let mut studio = Studio::new(Some(tools.clone()), dir.0.clone());
        studio.set_profile(Profile {
            width: 128,
            height: 72,
            frame_rate: Rate::new(30, 1).unwrap(),
            sample_rate: 48_000,
        });
        studio.import(source);
        poll_until(&mut studio, |s| !s.project.assets.is_empty());
        let asset = studio.project.assets.keys().next().unwrap().clone();
        studio.append(asset);
        assert_eq!(studio.project.duration().unwrap(), Frame(120));
        Self {
            studio,
            tools,
            _dir: dir,
        }
    }

    fn check_delivery(&mut self, before: u64, target: i64) {
        let s = &mut self.studio;
        // Check the first new image, not just the playhead or an eventual correction.
        poll_until(s, |s| s.preview_revision != before && s.preview.is_some());
        assert_eq!(s.playhead, target);
        let actual = s.preview.as_ref().unwrap();
        let plan = timeline::compile(&s.project, &s.base_dir).unwrap();
        let expected =
            timeline::preview(&plan, &self.tools, Frame(target), &CancelToken::default())
                .unwrap_or_else(|e| panic!("reference frame {target}: {e}"));
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );
        assert!(actual.rgba == expected.rgba, "wrong RGBA at frame {target}");
    }

    fn seek(&mut self, target: i64) {
        let before = self.studio.preview_revision;
        self.studio.seek(target);
        self.check_delivery(before, target);
    }
}

#[test]
fn sequential_reverse_and_random_seeks_match_across_gops() {
    let mut f = Fixture::new("seeks");
    for frame in (57..=62).chain((58..62).rev()).chain([106, 7, 85, 119, 0]) {
        f.seek(frame);
    }
}

#[test]
fn burst_cancels_superseded_seeks_and_allows_retry() {
    let mut f = Fixture::new("burst");
    f.seek(13);
    f.studio.seek(102);
    // Give the worker a chance to start; supersede even an already completed reply
    // without polling it into the monitor. Only the last request should surface.
    thread::sleep(Duration::from_millis(5));
    let burst = [17, 88, 89, 42, 103, 61];
    for frame in burst {
        f.studio.seek(frame);
    }
    f.seek(62);
    for frame in [102].into_iter().chain(burst) {
        f.seek(frame);
    }
}

#[test]
fn trim_and_undo_refresh_same_playhead_with_different_source_frames() {
    let mut f = Fixture::new("trim");
    f.seek(65);
    let original = f.studio.preview.as_ref().unwrap().rgba.clone();
    let clip = f.studio.selected_clip().unwrap();
    let trim = Edit::Trim {
        clip: clip.id.clone(),
        in_frame: SourceFrame::integer(13),
        out_frame: clip.out_frame,
        ripple: false,
    };
    let before = f.studio.preview_revision;
    f.studio.edit(trim);
    f.check_delivery(before, 65);
    assert!(f.studio.preview.as_ref().unwrap().rgba != original);

    let before = f.studio.preview_revision;
    f.studio.undo();
    f.check_delivery(before, 65);
    assert!(f.studio.preview.as_ref().unwrap().rgba == original);
}
