use shotcut::timeline::*;
#[test]
fn hold_and_linear_use_left_key_interpolation() {
    let mut s = Scalar::constant(5);
    s.keys = vec![
        Keyframe {
            at: Frame(0),
            value: 0,
            interpolation: Interpolation::Linear,
        },
        Keyframe {
            at: Frame(10),
            value: 100,
            interpolation: Interpolation::Hold,
        },
        Keyframe {
            at: Frame(20),
            value: 200,
            interpolation: Interpolation::Linear,
        },
    ];
    assert_eq!(s.sample(Frame(5)).unwrap(), 50);
    assert_eq!(s.sample(Frame(15)).unwrap(), 100);
    assert_eq!(s.sample(Frame(30)).unwrap(), 200);
}
#[test]
fn neutral_effects_and_clock_are_continuous() {
    let mut e = Effects::neutral(Frame(20));
    assert_eq!(e.opacity.value, 1_000_000);
    assert_eq!(e.brightness.value, 0);
    e.offset = Frame(7);
    assert_eq!(e.clock(Frame(3)).unwrap(), Frame(10));
    assert_eq!(e.clock(Frame(100)).unwrap(), Frame(20));
    e.scalar_mut(Property::Volume).value = -6000;
    assert_eq!(e.scalar(Property::Volume).value, -6000);
}
#[test]
fn malformed_keys_fail_instead_of_dividing_by_zero() {
    let s = Scalar {
        value: 0,
        keys: vec![
            Keyframe {
                at: Frame(1),
                value: 0,
                interpolation: Interpolation::Linear,
            },
            Keyframe {
                at: Frame(1),
                value: 10,
                interpolation: Interpolation::Linear,
            },
        ],
    };
    assert!(s.sample(Frame(1)).is_err());
}
#[test]
fn audio_track_rejects_visual_effects() {
    let mut p = Project::default();
    let id = AssetId::new("audio").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "a.wav".into(),
            duration: Frame(30),
            duration_rate: Rate::new(30, 1).unwrap(),
            video: None,
            audio: Some(AudioInfo {
                stream_index: 0,
                codec: "pcm_s16le".into(),
                sample_rate: 48000,
                channels: 2,
                time_base: Rate::new(1, 48000).unwrap(),
                start_pts: 0,
            }),
            still_image: false,
        },
    );
    let mut c = Clip {
        id: "audio-clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(30),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(30)),
    };
    p.tracks[1].clips.push(c.clone());
    validate(&p).unwrap();
    c.effects.blur = 1;
    p.tracks[1].clips[0] = c;
    let err = validate(&p).unwrap_err().to_string();
    assert!(err.contains("unsupported"), "{err}");
}
#[test]
fn fade_window_continuity_survives_split_offset() {
    let mut e = Effects::neutral(Frame(100));
    e.fade_in = Frame(20);
    e.fade_out = Frame(20);
    assert_eq!(e.fade_ppm(Frame(10)).unwrap(), 500000);
    let mut right = e.clone();
    right.offset = Frame(10);
    assert_eq!(
        right.fade_ppm(Frame(0)).unwrap(),
        e.fade_ppm(Frame(10)).unwrap()
    );
    assert_eq!(right.fade_ppm(Frame(80)).unwrap(), 500000);
}
#[test]
fn linear_interpolation_handles_full_i32_span() {
    let s = Scalar {
        value: 0,
        keys: vec![
            Keyframe {
                at: Frame(0),
                value: i32::MIN,
                interpolation: Interpolation::Linear,
            },
            Keyframe {
                at: Frame(i64::MAX),
                value: i32::MAX,
                interpolation: Interpolation::Linear,
            },
        ],
    };
    assert_eq!(s.sample(Frame(0)).unwrap(), i32::MIN);
    assert_eq!(s.sample(Frame(i64::MAX)).unwrap(), i32::MAX);
    assert!(s.sample(Frame(i64::MAX / 2)).unwrap().abs() <= 1);
}
#[test]
fn speed_independent_effect_clock_and_saturation_at_length() {
    let mut e = Effects::neutral(Frame(10));
    e.offset = Frame(8);
    e.opacity.keys = vec![
        Keyframe {
            at: Frame(0),
            value: 0,
            interpolation: Interpolation::Linear,
        },
        Keyframe {
            at: Frame(10),
            value: 1_000_000,
            interpolation: Interpolation::Hold,
        },
    ];
    assert_eq!(e.sample(Property::Opacity, Frame(1)).unwrap(), 900000);
    assert_eq!(e.sample(Property::Opacity, Frame(100)).unwrap(), 1_000_000);
}
