use shotcut::{
    analysis::{AnalysisError, AudioSource, extract_waveform, waveform_job},
    media::{CancelToken, Toolchain, probe_asset},
};
use std::{fs, path::PathBuf};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn real_unicode_float_wav_extract_and_source_freshness() {
    let tools = Toolchain::discover().expect("configured native FFmpeg required");
    let c = CancelToken::default();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("analysis-wav-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let _guard = Fixture(dir.clone());
    let path = dir.join("ÃƒÂ©Ã…Â¸Ã‚Â³ÃƒÂ¥Ã‚Â£Ã‚Â° & stereo.wav");
    let mut data = Vec::new();
    for i in 0..512 {
        let v = if i < 256 { 0f32 } else { 0.5 };
        data.extend(v.to_le_bytes());
        data.extend((-v * 2.).to_le_bytes());
    }
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(3u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(48000u32.to_le_bytes());
    wav.extend(384000u32.to_le_bytes());
    wav.extend(8u16.to_le_bytes());
    wav.extend(32u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    fs::write(&path, &wav).unwrap();
    let mut asset = probe_asset(&path, &tools, &c).unwrap();
    asset.path = path.file_name().unwrap().into();
    let source = AudioSource::resolve(&asset, &dir, &c).unwrap();
    let job = waveform_job(&source, &tools).unwrap();
    assert_eq!(job.executable, tools.ffmpeg);
    assert!(job.args.iter().any(|x| x == "0:0"));
    let result = extract_waveform(&source, &tools, &c).unwrap();
    assert_eq!(result.decoded_frames, 512);
    assert_eq!(result.source_origin_samples, 0);
    assert_eq!(result.bins.len(), 2);
    assert_eq!(result.bins[0][0].rms, 0.);
    assert!((result.bins[1][0].rms - 0.5).abs() < 1e-6);
    assert!((result.bins[1][1].min + 1.).abs() < 1e-6);
    assert_eq!(fs::read(&path).unwrap(), wav);
    fs::create_dir(dir.join("nested")).unwrap();
    fs::write(dir.join("nested").join(path.file_name().unwrap()), &wav).unwrap();
    let mut nested = asset.clone();
    nested.path = PathBuf::from("nested").join(path.file_name().unwrap());
    assert!(AudioSource::resolve(&nested, &dir, &c).is_ok());
    fs::write(&path, b"changed").unwrap();
    assert!(matches!(
        extract_waveform(&source, &tools, &c),
        Err(AnalysisError::Invalid(_))
    ));
    asset.path = "../escape.wav".into();
    assert!(matches!(
        AudioSource::resolve(&asset, &dir, &c),
        Err(AnalysisError::Invalid(_))
    ));
}
#[test]
fn metadata_no_audio_paths_and_24h_guard() {
    use shotcut::{
        domain::{AudioInfo, Frame, Rate},
        timeline::Asset,
    };
    let c = CancelToken::default();
    let mut a = Asset {
        path: "safe.wav".into(),
        duration: Frame(1),
        duration_rate: Rate { num: 1, den: 1 },
        video: None,
        audio: None,
        still_image: false,
    };
    assert!(matches!(
        AudioSource::resolve(&a, std::path::Path::new("."), &c),
        Err(AnalysisError::Invalid(_))
    ));
    a.audio = Some(AudioInfo {
        stream_index: 3,
        codec: "pcm_f32le".into(),
        sample_rate: 48000,
        channels: 2,
        time_base: Rate { num: 1, den: 48000 },
        start_pts: 0,
    });
    for path in [
        "../unsafe.wav",
        "/root.wav",
        "C:/unsafe.wav",
        "//server/file.wav",
        "file:unsafe.wav",
        "a.wav:ads",
        "a\0b.wav",
    ] {
        a.path = path.into();
        assert!(
            matches!(
                AudioSource::resolve(&a, std::path::Path::new("."), &c),
                Err(AnalysisError::Invalid(_))
            ),
            "{path}"
        );
    }
    a.path = "safe.wav".into();
    a.duration = Frame(86401);
    assert!(matches!(
        AudioSource::resolve(&a, std::path::Path::new("."), &c),
        Err(AnalysisError::Limit(_))
    ));
}
#[test]
fn source_symlink_swap_is_rejected_before_executable_spawn() {
    use shotcut::{
        domain::{AudioInfo, Frame, Rate},
        timeline::Asset,
    };
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("analysis-path-swap-{}", std::process::id()));
    fs::create_dir_all(&fixture).unwrap();
    let _guard = Fixture(fixture.clone());
    let root = fixture.join("root");
    let first = root.join("first");
    let second = root.join("second");
    let outside = fixture.join("outside");
    for dir in [&first, &second, &outside] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("audio.wav"), b"unchanged source fixture").unwrap();
    }
    let link = root.join("selected");
    fn link_dir(target: &std::path::Path, link: &std::path::Path) {
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(target, link)
            .expect("native symlink permission required");
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
    }
    fn unlink_dir(link: &std::path::Path) {
        #[cfg(windows)]
        fs::remove_dir(link).unwrap();
        #[cfg(unix)]
        fs::remove_file(link).unwrap();
    }
    link_dir(&first, &link);
    let asset = Asset {
        path: "selected/audio.wav".into(),
        duration: Frame(1),
        duration_rate: Rate { num: 1, den: 1 },
        video: None,
        still_image: false,
        audio: Some(AudioInfo {
            stream_index: 0,
            codec: "pcm_f32le".into(),
            sample_rate: 48000,
            channels: 2,
            time_base: Rate { num: 1, den: 48000 },
            start_pts: 0,
        }),
    };
    let cancel = CancelToken::default();
    let tools = Toolchain {
        ffmpeg: fixture.join("must-not-spawn.exe"),
        ffprobe: fixture.join("unused.exe"),
    };
    let source = AudioSource::resolve(&asset, &root, &cancel).unwrap();
    assert!(
        waveform_job(&source, &tools).is_ok(),
        "unchanged target must remain fresh"
    );
    for target in [&second, &outside] {
        unlink_dir(&link);
        link_dir(target, &link);
        assert!(
            matches!(
                extract_waveform(&source, &tools, &cancel),
                Err(AnalysisError::Invalid(_))
            ),
            "swapped source must fail freshness, not reach missing executable: {target:?}"
        );
        assert!(matches!(
            waveform_job(&source, &tools),
            Err(AnalysisError::Invalid(_))
        ));
    }
    unlink_dir(&link);
    link_dir(&first, &link);
    assert!(waveform_job(&source, &tools).is_ok());
    unlink_dir(&link);
}
