use shotcut::{
    chapter_io,
    timeline::{self, Frame, Marker, Project, Rate, SubtitleCue, SubtitleTrack, TextStyle},
};

fn project(rate: Rate, duration: i64, markers: &[(i64, &str)]) -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = rate;
    if duration > 0 {
        let mut track = SubtitleTrack::new("subs", "Duration");
        track.cues.push(SubtitleCue {
            id: "duration".into(),
            start: Frame(0),
            end: Frame(duration),
            text: "Subtitle extends project duration".into(),
            style: TextStyle::default(),
        });
        p.subtitle_tracks.push(track);
    }
    p.markers = markers
        .iter()
        .map(|&(at, label)| Marker {
            at: Frame(at),
            label: label.into(),
        })
        .collect();
    p
}

fn standard(duration: i64, markers: &[(i64, &str)]) -> Project {
    project(
        Rate {
            num: 30000,
            den: 1001,
        },
        duration,
        markers,
    )
}

fn error(p: &Project) -> String {
    chapter_io::encode(p)
        .expect_err("invalid chapter export must fail")
        .to_string()
}

#[test]
fn exact_rational_goldens() {
    let cases = [
        (
            Rate { num: 25, den: 1 },
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/25\nSTART=0\nEND=30\ntitle=First\n[CHAPTER]\nTIMEBASE=1/25\nSTART=30\nEND=90\ntitle=Second\n",
        ),
        (
            Rate {
                num: 24000,
                den: 1001,
            },
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/24000\nSTART=0\nEND=30\ntitle=First\n[CHAPTER]\nTIMEBASE=1001/24000\nSTART=30\nEND=90\ntitle=Second\n",
        ),
        (
            Rate {
                num: 30000,
                den: 1001,
            },
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=0\nEND=30\ntitle=First\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=30\nEND=90\ntitle=Second\n",
        ),
        (
            Rate {
                num: 60000,
                den: 1001,
            },
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/60000\nSTART=0\nEND=30\ntitle=First\n[CHAPTER]\nTIMEBASE=1001/60000\nSTART=30\nEND=90\ntitle=Second\n",
        ),
    ];
    for (rate, expected) in cases {
        let p = project(rate, 90, &[(30, "Second"), (0, "First")]);
        let before = p.clone();
        let bytes = chapter_io::encode(&p).unwrap();
        assert_eq!(bytes, expected.as_bytes(), "rate {rate:?}");
        assert_eq!(p, before, "sorting must not mutate caller order");
        assert!(!bytes.starts_with(&[0xef, 0xbb, 0xbf]));
        assert!(!bytes.contains(&b'\r'));
        assert!(bytes.ends_with(b"\n") && !bytes.ends_with(b"\n\n"));
    }
}

#[test]
fn chapter_validation_whole_project_first() {
    let mut p = Project {
        notes: "x".repeat(65537),
        ..Project::default()
    };
    let canonical = timeline::validate(&p).unwrap_err().to_string();
    assert!(
        error(&p).contains(&canonical),
        "whole project validation must precede zero-duration/no-marker checks"
    );
    p = standard(90, &[(0, "bad\nlabel"), (0, "duplicate")]);
    p.subtitle_tracks[0].cues[0].text.clear();
    let canonical = timeline::validate(&p).unwrap_err().to_string();
    assert!(
        error(&p).contains(&canonical),
        "unrelated invalid subtitle must precede title/duplicate checks"
    );
    p = standard(90, &[(0, "x")]);
    p.tracks.push(p.tracks[0].clone());
    let canonical = timeline::validate(&p).unwrap_err().to_string();
    assert!(error(&p).contains(&canonical));
}

#[test]
fn chapter_validation_requires_duration_and_markers() {
    let p = standard(0, &[(900, "Markers never extend duration")]);
    assert_eq!(p.duration().unwrap(), Frame(0));
    assert!(error(&p).contains("duration"));
    let p = standard(90, &[]);
    assert!(error(&p).contains("marker"), "no header-only success");
}

#[test]
fn chapter_validation_rejects_duplicate_nonpositive_and_outside_intervals_with_original_index() {
    for (markers, index, frame) in [
        (vec![(30, "later"), (0, "first"), (30, "duplicate")], 2, 30),
        (vec![(90, "at end"), (0, "first")], 0, 90),
        (vec![(0, "first"), (91, "past end")], 1, 91),
    ] {
        let p = standard(90, &markers);
        timeline::validate(&p).unwrap();
        let message = error(&p);
        assert!(message.contains(&format!("index {index}")), "{message}");
        assert!(message.contains(&format!("frame {frame}")), "{message}");
    }
}

#[test]
fn chapter_validation_domain_limits_remain_compatible() {
    let mut p = standard(90, &[(0, "")]);
    timeline::validate(&p).unwrap();
    assert!(chapter_io::encode(&p).is_err());
    p.markers[0].at = Frame(-1);
    let canonical = timeline::validate(&p).unwrap_err().to_string();
    assert!(error(&p).contains(&canonical));
    p.markers[0].at = Frame(0);
    p.markers[0].label = "🦀".repeat(1025);
    let canonical = timeline::validate(&p).unwrap_err().to_string();
    assert!(error(&p).contains(&canonical));
    p.markers = vec![
        Marker {
            at: Frame(0),
            label: "x".into()
        };
        4097
    ];
    let canonical = timeline::validate(&p).unwrap_err().to_string();
    assert!(error(&p).contains(&canonical));
}

#[test]
fn chapter_ticks_no_intro_and_subtitle_extended_end() {
    let p = standard(90, &[(30, "Only")]);
    assert_eq!(p.duration().unwrap(), Frame(90));
    assert_eq!(
        chapter_io::encode(&p).unwrap(),
        b";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=30\nEND=90\ntitle=Only\n"
    );
}

#[test]
fn chapter_ticks_i64_max_is_not_rounded_or_subtracted() {
    let p = standard(i64::MAX, &[(i64::MAX - 1, "Last tick")]);
    timeline::validate(&p).unwrap();
    assert_eq!(chapter_io::encode(&p).unwrap(), b";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=9223372036854775806\nEND=9223372036854775807\ntitle=Last tick\n");
}

#[test]
fn chapter_validation_rational_components() {
    for rate in [
        Rate { num: 0, den: 1 },
        Rate { num: 25, den: 0 },
        Rate { num: 50, den: 2 },
        Rate { num: 121, den: 1 },
        Rate {
            num: 2147483648,
            den: 2147483647,
        },
        Rate {
            num: 2147483649,
            den: 2147483648,
        },
    ] {
        assert!(
            chapter_io::encode(&project(rate, 90, &[(0, "x")])).is_err(),
            "{rate:?}"
        );
    }
    let p = project(
        Rate {
            num: 2147483647,
            den: 2147483646,
        },
        90,
        &[(0, "x")],
    );
    assert_eq!(
        chapter_io::encode(&p).unwrap(),
        b";FFMETADATA1\n[CHAPTER]\nTIMEBASE=2147483646/2147483647\nSTART=0\nEND=90\ntitle=x\n"
    );
}

#[test]
fn title_and_byte_boundaries_escape_once_preserve_unicode_and_equal_titles() {
    let p = standard(90, &[(0, "A=B;C#D\\E"), (30, "A=B;C#D\\E")]);
    assert_eq!(chapter_io::encode(&p).unwrap(), b";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=0\nEND=30\ntitle=A\\=B\\;C\\#D\\\\E\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=30\nEND=90\ntitle=A\\=B\\;C\\#D\\\\E\n");
    let label = "É  漢🦀 e\u{301} A\u{a0}B \\n literal";
    let p = standard(90, &[(0, label)]);
    let bytes = chapter_io::encode(&p).unwrap();
    assert!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .ends_with("title=É  漢🦀 e\u{301} A\u{a0}B \\\\n literal\n")
    );
    let p = standard(90, &[(0, "line\nactual")]);
    assert!(chapter_io::encode(&p).is_err());
}

#[test]
fn title_and_byte_boundaries_reject_blank_and_every_unicode_edge_whitespace() {
    for label in ["", " ", "\u{a0}\u{2003}"] {
        assert!(
            chapter_io::encode(&standard(90, &[(0, label)])).is_err(),
            "{label:?}"
        );
    }
    for scalar in (0..=0x10ffff)
        .filter_map(char::from_u32)
        .filter(|c| c.is_whitespace())
    {
        for label in [format!("{scalar}valid"), format!("valid{scalar}")] {
            let p = standard(90, &[(0, &label)]);
            timeline::validate(&p).unwrap();
            assert!(
                chapter_io::encode(&p).is_err(),
                "edge whitespace U+{:04X}",
                scalar as u32
            );
        }
    }
}

#[test]
fn title_and_byte_boundaries_reject_every_unicode_control_and_line_separator() {
    for scalar in (0..=0x10ffff)
        .filter_map(char::from_u32)
        .filter(|c| c.is_control())
        .chain(['\u{2028}', '\u{2029}'])
    {
        let label = format!("A{scalar}B");
        let p = standard(90, &[(0, &label)]);
        timeline::validate(&p).unwrap();
        assert!(
            chapter_io::encode(&p).is_err(),
            "interior forbidden U+{:04X}",
            scalar as u32
        );
    }
}

#[test]
fn title_and_byte_boundaries_terminal_backslash_in_nonfinal_and_final_positions() {
    for markers in [
        vec![(0, "bad\\"), (30, "good")],
        vec![(0, "good"), (30, "bad\\")],
    ] {
        let p = standard(90, &markers);
        timeline::validate(&p).unwrap();
        let index = if markers[0].1.ends_with('\\') { 0 } else { 1 };
        let message = error(&p);
        assert!(message.contains(&format!("index {index}")), "{message}");
        assert!(message.contains("backslash"), "{message}");
    }
}

#[test]
fn title_and_byte_boundaries_allow_1024_multibyte_scalars() {
    let label = "🦀".repeat(1024);
    let p = standard(90, &[(0, &label)]);
    timeline::validate(&p).unwrap();
    let bytes = chapter_io::encode(&p).unwrap();
    assert!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .ends_with(&("title=".to_owned() + &label + "\n"))
    );
}

#[test]
fn title_and_byte_boundaries_enforce_output_cap_after_escapes_and_utf8() {
    for label in ["=".repeat(1024), "🦀".repeat(1024)] {
        let mut p = standard(4096, &[]);
        p.markers = (0..4096)
            .map(|at| Marker {
                at: Frame(at),
                label: label.clone(),
            })
            .collect();
        timeline::validate(&p).unwrap();
        let message = error(&p);
        assert!(message.contains("4 MiB"), "{message}");
    }
}
