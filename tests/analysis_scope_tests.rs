use shotcut::{analysis::scopes::*, media::CancelToken, render::PreviewFrame};
use std::time::{Duration, Instant};

fn stamp(revision: u64) -> FrameStamp {
    FrameStamp {
        epoch: 7,
        image_revision: revision,
    }
}
fn image(width: u32, height: u32, pixels: &[[u8; 4]]) -> PreviewFrame {
    PreviewFrame {
        width,
        height,
        rgba: pixels.iter().flatten().copied().collect(),
    }
}
fn solid(width: u32, height: u32, pixel: [u8; 4]) -> PreviewFrame {
    PreviewFrame {
        width,
        height,
        rgba: pixel.repeat((width * height) as usize),
    }
}
fn measure(frame: &PreviewFrame) -> ScopeData {
    scopes(
        stamp(1),
        &RgbaSample::from_frame(frame).unwrap(),
        &CancelToken::default(),
    )
    .unwrap()
}
fn check_mass(data: &ScopeData) {
    assert_eq!(data.density_yrgb.len(), 4 * 128 * 256);
    for channel in 0..4 {
        assert_eq!(
            data.histogram_yrgb[channel].iter().sum::<u32>(),
            data.sampled_pixels
        );
        assert_eq!(
            data.density_yrgb[channel * 128 * 256..(channel + 1) * 128 * 256]
                .iter()
                .sum::<u32>(),
            data.sampled_pixels
        );
    }
}
#[test]
fn exact_rec709_histograms_density_layout_and_alpha_policy() {
    let frame = image(
        5,
        1,
        &[
            [0, 0, 0, 0],
            [255, 255, 255, 0],
            [255, 0, 0, 255],
            [0, 255, 0, 128],
            [0, 0, 255, 255],
        ],
    );
    let result = measure(&frame);
    assert_eq!(result.stamp, stamp(1));
    assert_eq!(result.sampled_pixels, 5);
    check_mass(&result);
    for (x, pixel) in [
        [0, 0, 0],
        [255, 255, 255],
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
    ]
    .iter()
    .enumerate()
    {
        let y = [0, 255, 54, 182, 18][x];
        for (channel, value) in [y, pixel[0], pixel[1], pixel[2]].into_iter().enumerate() {
            assert_eq!(
                result.density_yrgb[channel * 128 * 256 + value * 128 + x * 127 / 4],
                1
            );
        }
    }
    assert_eq!(result.histogram_yrgb[0][0], 1);
    assert_eq!(result.histogram_yrgb[0][255], 1);
    assert_eq!(result.histogram_yrgb[1][255], 2);
}
#[test]
fn sampling_is_bounded_deterministic_and_preserves_endpoints() {
    let mut frame = solid(4096, 4096, [0, 0, 0, 255]);
    frame.rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
    let end = frame.rgba.len();
    frame.rgba[end - 4..].copy_from_slice(&[0, 0, 255, 255]);
    let sample = RgbaSample::from_frame(&frame).unwrap();
    assert_eq!(sample.original_dimensions(), (4096, 4096));
    assert_eq!(sample.sampled_dimensions(), (256, 144));
    assert_eq!(sample.sampled_pixels(), 256 * 144);
    drop(frame); // sample owns only the bounded copy
    let first = scopes(stamp(1), &sample, &CancelToken::default()).unwrap();
    let second = scopes(stamp(1), &sample, &CancelToken::default()).unwrap();
    assert_eq!(first.histogram_yrgb, second.histogram_yrgb);
    assert_eq!(first.density_yrgb, second.density_yrgb);
    assert_eq!(first.histogram_yrgb[1][255], 1);
    assert_eq!(first.density_yrgb[128 * 256 + 255 * 128], 1);
    assert_eq!(first.density_yrgb[3 * 128 * 256 + 255 * 128 + 127], 1);
    check_mass(&first);
}
#[test]
fn invalid_dimensions_and_nonexact_rgba_length_are_rejected() {
    for (width, height) in [(0, 1), (1, 0), (4097, 1), (1, 4097), (u32::MAX, u32::MAX)] {
        assert!(matches!(
            RgbaSample::from_frame(&PreviewFrame {
                width,
                height,
                rgba: vec![]
            }),
            Err(ScopeError::InvalidDimensions { .. })
        ));
    }
    for actual in [0, 3, 5] {
        assert!(
            matches!(RgbaSample::from_frame(&PreviewFrame {width:1,height:1,rgba:vec![0;actual]}),Err(ScopeError::InvalidLayout {expected:4,actual:n}) if n==actual)
        );
    }
    let single = measure(&solid(1, 1, [17, 17, 17, 0]));
    assert_eq!(single.histogram_yrgb[0][17], 1);
    assert_eq!(single.density_yrgb[17 * 128], 1);
    check_mass(&single);
}
#[test]
fn reduction_honors_precancel() {
    let sample = RgbaSample::from_frame(&solid(1, 1, [0; 4])).unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(matches!(
        scopes(stamp(1), &sample, &cancel),
        Err(ScopeError::Cancelled)
    ));
}
fn wait_latest(handle: &ScopeHandle, expected: FrameStamp) -> ScopeData {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(reply) = handle.poll() {
            let data = reply.unwrap();
            assert_eq!(
                data.stamp, expected,
                "stale completion escaped latest-only slot"
            );
            return data;
        }
        assert!(Instant::now() < deadline, "worker did not finish");
        std::thread::yield_now();
    }
}
#[test]
fn latest_only_bursts_invalidation_and_stale_submission() {
    let handle = ScopeHandle::start().unwrap();
    for revision in 1..=200 {
        let reply = handle.request(
            stamp(revision),
            RgbaSample::from_frame(&solid(256, 144, [revision as u8, 0, 0, 255])).unwrap(),
        );
        assert!(matches!(reply, ScopeSubmit::Queued | ScopeSubmit::Replaced));
    }
    let result = wait_latest(&handle, stamp(200));
    assert_eq!(result.histogram_yrgb[1][200], 256 * 144);
    assert!(handle.poll().is_none());
    assert_eq!(
        handle.request(
            stamp(199),
            RgbaSample::from_frame(&solid(1, 1, [0; 4])).unwrap()
        ),
        ScopeSubmit::Stale
    );
    handle.request(
        stamp(201),
        RgbaSample::from_frame(&solid(256, 144, [255; 4])).unwrap(),
    );
    handle.invalidate(8);
    assert!(handle.poll().is_none());
    assert_eq!(
        handle.request(
            stamp(999),
            RgbaSample::from_frame(&solid(1, 1, [0; 4])).unwrap()
        ),
        ScopeSubmit::Stale
    );
    let new = FrameStamp {
        epoch: 8,
        image_revision: 0,
    };
    handle.request(
        new,
        RgbaSample::from_frame(&solid(1, 1, [0, 0, 255, 255])).unwrap(),
    );
    assert_eq!(wait_latest(&handle, new).histogram_yrgb[3][255], 1);
}
#[test]
fn drop_does_not_wait_for_pending_work() {
    let handle = ScopeHandle::start().unwrap();
    handle.request(
        stamp(1),
        RgbaSample::from_frame(&solid(256, 144, [0; 4])).unwrap(),
    );
    let start = Instant::now();
    drop(handle);
    assert!(start.elapsed() < Duration::from_millis(200));
}
#[test]
fn public_canonical_preview_colors_gap_and_grayscale_are_measured() {
    use shotcut::{
        domain::{AssetId, Frame, Rate, VideoInfo},
        media::Toolchain,
        render::timeline,
        timeline::{Asset, Clip, Effects, Project, SourceFrame},
    };
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let tools =
        Toolchain::discover().expect("FFmpeg/ffprobe required for actual scope preview test");
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "analysis-scopes-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&base).unwrap();
    let fixture = Fixture(base);
    let output = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x48:r=30:d=1",
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "bgra",
        ])
        .arg(fixture.0.join("red.mkv"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let original = std::fs::read(fixture.0.join("red.mkv")).unwrap();
    let mut project = Project::default();
    project.profile.width = 64;
    project.profile.height = 48;
    let id = AssetId::new("scopes-source").unwrap();
    project.assets.insert(
        id.clone(),
        Asset {
            path: "red.mkv".into(),
            duration: Frame(30),
            duration_rate: Rate::new(30, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 64,
                height: 48,
                frame_rate: Rate::new(30, 1).unwrap(),
                time_base: Rate::new(1, 30).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    project.tracks[0].clips.push(Clip {
        id: "scope-clip".into(),
        asset_id: id,
        start: Frame(5),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(10),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(10)),
    });
    let plan = timeline::compile(&project, &fixture.0).unwrap();
    let gap =
        measure(&timeline::preview(&plan, &tools, Frame(0), &CancelToken::default()).unwrap());
    let red =
        measure(&timeline::preview(&plan, &tools, Frame(5), &CancelToken::default()).unwrap());
    check_mass(&gap);
    check_mass(&red);
    assert_eq!(gap.histogram_yrgb[0][0], gap.sampled_pixels);
    assert_eq!(gap.histogram_yrgb[1][0], gap.sampled_pixels);
    assert_eq!(
        red.histogram_yrgb[1][245..=255].iter().sum::<u32>(),
        red.sampled_pixels
    );
    assert_eq!(
        red.histogram_yrgb[2][0..=5].iter().sum::<u32>(),
        red.sampled_pixels
    );
    assert_eq!(
        red.histogram_yrgb[3][0..=5].iter().sum::<u32>(),
        red.sampled_pixels
    );
    assert_eq!(
        red.histogram_yrgb[0][50..=55].iter().sum::<u32>(),
        red.sampled_pixels
    );
    project.tracks[0].clips[0].effects.grayscale = true;
    let gray_plan = timeline::compile(&project, &fixture.0).unwrap();
    let gray =
        measure(&timeline::preview(&gray_plan, &tools, Frame(5), &CancelToken::default()).unwrap());
    check_mass(&gray);
    assert_ne!(gray.histogram_yrgb, red.histogram_yrgb);
    assert_eq!(gray.histogram_yrgb[1], gray.histogram_yrgb[2]);
    assert_eq!(gray.histogram_yrgb[2], gray.histogram_yrgb[3]);
    assert_eq!(std::fs::read(fixture.0.join("red.mkv")).unwrap(), original);
}
#[test]
fn all_grayscale_code_values_and_nontrivial_luma_rounding_are_exact() {
    let pixels: Vec<[u8; 4]> = (0..=255).map(|value| [value, value, value, 0]).collect();
    let gray = measure(&image(256, 1, &pixels));
    check_mass(&gray);
    for channel in 0..4 {
        assert!(gray.histogram_yrgb[channel].iter().all(|count| *count == 1));
        for value in 0..256 {
            assert_eq!(
                gray.density_yrgb[channel * 128 * 256 + value * 128 + value * 127 / 255],
                1
            );
        }
    }
    let mixed = measure(&image(
        4,
        1,
        &[
            [1, 1, 0, 0],
            [1, 0, 1, 1],
            [17, 33, 199, 128],
            [255, 254, 253, 255],
        ],
    ));
    for value in [1, 0, 42, 254] {
        assert_eq!(mixed.histogram_yrgb[0][value], 1);
    }
    check_mass(&mixed);
}
#[test]
fn completed_slots_are_replaced_and_same_stamp_can_be_resubmitted() {
    let handle = ScopeHandle::start().unwrap();
    let same = stamp(u64::MAX);
    handle.request(
        same,
        RgbaSample::from_frame(&solid(1, 1, [255, 0, 0, 0])).unwrap(),
    );
    assert_eq!(wait_latest(&handle, same).histogram_yrgb[1][255], 1);
    handle.request(
        same,
        RgbaSample::from_frame(&solid(1, 1, [0, 255, 0, 0])).unwrap(),
    );
    assert_eq!(wait_latest(&handle, same).histogram_yrgb[2][255], 1);
    handle.invalidate(same.epoch);
    assert!(handle.poll().is_none());
    let reset = stamp(0);
    handle.request(
        reset,
        RgbaSample::from_frame(&solid(1, 1, [0, 0, 255, 0])).unwrap(),
    );
    assert_eq!(wait_latest(&handle, reset).histogram_yrgb[3][255], 1);
}
