//! Public-API contract tests; production APIs are intentionally absent in the initial RED phase.
use shotcut::{
    chapter_io::{ChapterFormat, YoutubeError, encode_youtube},
    timeline::{self, Frame, Marker, Project, Rate, SubtitleCue, SubtitleTrack, TextStyle},
};

const RATES: [Rate; 2] = [
    Rate { num: 30, den: 1 },
    Rate {
        num: 30000,
        den: 1001,
    },
];

fn project(rate: Rate, duration: i64, markers: &[(i64, &str)]) -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = rate;
    p.notes = "Caller notes: café e\u{301}".into();
    p.tracks[0].hidden = true;
    p.tracks[1].muted = true;
    if duration > 0 {
        let mut track = SubtitleTrack::new("duration-track", "Hidden duration");
        track.hidden = true;
        track.locked = true;
        track.cues.push(SubtitleCue {
            id: "duration-cue".into(),
            start: Frame(0),
            end: Frame(duration),
            text: "Hidden subtitles still establish project duration".into(),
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

// Every actual encoder call snapshots the COMPLETE Project, on success and failure.
fn encode_unchanged(p: &Project) -> Result<Vec<u8>, YoutubeError> {
    let before = p.clone();
    let result = encode_youtube(p);
    assert_eq!(
        p, &before,
        "encoder must not mutate any part of the caller's Project"
    );
    result
}

// Exhaustiveness deliberately pins the seven-variant public contract (no wildcard).
fn error_kind(error: &YoutubeError) -> &'static str {
    match error {
        YoutubeError::Project(_) => "Project",
        YoutubeError::Duration => "Duration",
        YoutubeError::MarkerCount { .. } => "MarkerCount",
        YoutubeError::Marker { .. } => "Marker",
        YoutubeError::Arithmetic => "Arithmetic",
        YoutubeError::OutputLimit => "OutputLimit",
        YoutubeError::Allocation => "Allocation",
    }
}

fn expect_error(p: &Project, expected: YoutubeError) {
    let actual = encode_unchanged(p).expect_err("whole export must reject, not filter or repair");
    assert_eq!(actual, expected, "unexpected {} error", error_kind(&actual));
}

fn expect_marker(p: &Project, index: usize, frame: i64, reason: &'static str) {
    timeline::validate(p).expect("fixture must be canonically valid");
    expect_error(
        p,
        YoutubeError::Marker {
            index,
            frame,
            reason,
        },
    );
}

fn expect_project(p: &Project) {
    let canonical = timeline::validate(p).expect_err("fixture must violate canonical validation");
    expect_error(p, YoutubeError::Project(canonical));
}

fn expect_bytes(p: &Project, expected: &str) {
    timeline::validate(p).expect("fixture must be canonically valid");
    let bytes = encode_unchanged(p).expect("valid complete chapter list");
    assert_eq!(bytes, expected.as_bytes());
    assert!(!bytes.starts_with(&[0xef, 0xbb, 0xbf]), "no BOM");
    assert!(!bytes.contains(&b'\r'), "LF only");
    assert!(bytes.ends_with(b"\n") && !bytes.ends_with(b"\n\n"));
}

// Catches changed default/suffixes, non-const extension, missing derives/error conversion/API shape.
#[test]
pub fn youtube_public_format_and_error_contract() {
    fn format_traits<T: Clone + Copy + std::fmt::Debug + Default + Eq + PartialEq>() {}
    fn error_traits<T: Clone + std::fmt::Debug + Eq + PartialEq + std::error::Error>() {}
    format_traits::<ChapterFormat>();
    error_traits::<YoutubeError>();
    const LEGACY: &str = ChapterFormat::Ffmetadata.extension();
    const TEXT: &str = ChapterFormat::YoutubeText.extension();
    assert_eq!(ChapterFormat::default(), ChapterFormat::Ffmetadata);
    assert_ne!(ChapterFormat::Ffmetadata, ChapterFormat::YoutubeText);
    assert_eq!((LEGACY, TEXT), ("ffmetadata", "txt"));
    let converted: YoutubeError = timeline::Error::Overflow.into();
    assert_eq!(converted, YoutubeError::Project(timeline::Error::Overflow));
    let _: fn(&Project) -> Result<Vec<u8>, YoutubeError> = encode_youtube;
}

// Catches unsorted emission, rounded NTSC seconds, invented Intro/header, or caller mutation.
#[test]
pub fn youtube_goldens() {
    for rate in RATES {
        let p = project(rate, 900, &[(600, "C"), (0, "A"), (300, "B")]);
        expect_bytes(&p, "00:00 A\n00:10 B\n00:20 C\n");
    }
}

// Catches skipping unrelated project validation or replacing canonical limits with codec errors.
#[test]
pub fn youtube_validation_order() {
    let mut p = project(RATES[0], 0, &[]);
    p.notes = "x".repeat(65537);
    expect_project(&p); // Project before Duration and MarkerCount.
    p = project(
        RATES[0],
        900,
        &[(0, "bad\nlabel"), (0, "duplicate"), (600, "C")],
    );
    p.subtitle_tracks[0].cues[0].text.clear();
    expect_project(&p); // Unrelated cue before marker/title validation.
    p = project(RATES[0], 900, &[(0, "A"), (300, "B"), (600, "C")]);
    p.tracks.push(p.tracks[0].clone());
    expect_project(&p);
    for rate in [
        Rate { num: 0, den: 1 },
        Rate { num: 30, den: 0 },
        Rate { num: 60, den: 2 },
        Rate { num: 121, den: 1 },
        Rate { num: 1, den: 2 },
    ] {
        expect_project(&project(rate, 900, &[(0, "A"), (300, "B"), (600, "C")]));
    }
    p = project(RATES[0], 900, &[(-1, "A"), (300, "B"), (600, "C")]);
    expect_project(&p);
    p.markers[0].at = Frame(0);
    p.markers[0].label = "😀".repeat(1025);
    expect_project(&p);
    p.markers = vec![
        Marker {
            at: Frame(0),
            label: "A".into()
        };
        4097
    ];
    expect_project(&p);
}

// Catches marker-derived duration, hidden-cue exclusion, Duration/count precedence and count off-by-one.
#[test]
pub fn youtube_duration_then_marker_count() {
    let p = project(RATES[0], 0, &[(0, "A"), (300, "B"), (600, "C")]);
    assert_eq!(p.duration().unwrap(), Frame(0));
    expect_error(&p, YoutubeError::Duration);
    expect_error(&project(RATES[0], 0, &[]), YoutubeError::Duration);
    for found in 0..3 {
        let markers = [(0, "A"), (300, "B")];
        expect_error(
            &project(RATES[0], 900, &markers[..found]),
            YoutubeError::MarkerCount { found },
        );
    }
    expect_bytes(
        &project(RATES[0], 900, &[(0, "A"), (300, "B"), (600, "C")]),
        "00:00 A\n00:10 B\n00:20 C\n",
    );
}

// Catches reporting sorted indices, accepting duplicate/end markers, or checking first_start too early.
#[test]
pub fn youtube_marker_pass_order_and_original_indices() {
    expect_marker(
        &project(
            RATES[0],
            900,
            &[(600, "C"), (0, "A"), (300, "B"), (300, "dup")],
        ),
        3,
        300,
        "duplicate_start",
    );
    expect_marker(
        &project(RATES[0], 900, &[(900, "end"), (0, "A"), (300, "B")]),
        0,
        900,
        "outside_duration",
    );
    expect_marker(
        &project(RATES[0], 900, &[(901, "past"), (0, "A"), (300, "B")]),
        0,
        901,
        "outside_duration",
    );
    expect_marker(
        &project(RATES[0], 900, &[(600, "C"), (1, "A"), (300, "B")]),
        1,
        1,
        "first_start",
    );
    expect_marker(
        &project(RATES[0], 900, &[(30, "A"), (900, "end"), (600, "C")]),
        1,
        900,
        "outside_duration",
    );
    expect_marker(
        &project(RATES[0], 900, &[(30, "A"), (30, "dup"), (600, "C")]),
        1,
        30,
        "duplicate_start",
    );
    expect_marker(
        &project(
            RATES[0],
            900,
            &[(900, "end"), (300, "B"), (0, "A"), (300, "dup")],
        ),
        3,
        300,
        "duplicate_start",
    );
}

// Catches per-interval interleaving, floored-D tails, and loss of original earlier/later indices.
#[test]
pub fn youtube_timing_precedence_and_tail() {
    for rate in RATES {
        expect_marker(
            &project(rate, 900, &[(0, "A"), (299, "B"), (600, "C")]),
            1,
            299,
            "emitted_gap",
        );
        expect_marker(
            &project(rate, 900, &[(0, "A"), (301, "B"), (600, "C")]),
            1,
            301,
            "short_interval",
        );
        expect_marker(
            &project(rate, 900, &[(0, "A"), (300, "B"), (601, "C")]),
            2,
            601,
            "short_interval",
        );
        expect_bytes(
            &project(rate, 901, &[(0, "A"), (300, "B"), (601, "C")]),
            "00:00 A\n00:10 B\n00:20 C\n",
        );
        expect_marker(
            &project(rate, 1200, &[(0, "A"), (301, "B"), (600, "C"), (899, "D")]),
            3,
            899,
            "emitted_gap",
        ); // Later emitted gap wins over earlier true short interval.
        expect_marker(
            &project(rate, 900, &[(600, "C"), (0, "A"), (299, "B")]),
            2,
            299,
            "emitted_gap",
        );
        expect_marker(
            &project(rate, 900, &[(600, "C"), (0, "A"), (301, "B")]),
            2,
            301,
            "short_interval",
        );
    }
}

// Catches HH padding/hour cutoff, narrowing before limit checks, D capping and timestamp-pass interleaving.
#[test]
pub fn youtube_wide_boundaries() {
    let one = Rate { num: 1, den: 1 };
    expect_bytes(
        &project(one, 3610, &[(3600, "C"), (0, "A"), (3590, "B")]),
        "00:00 A\n59:50 B\n01:00:00 C\n",
    );
    expect_bytes(
        &project(one, 360009, &[(359999, "C"), (0, "A"), (359989, "B")]),
        "00:00 A\n99:59:49 B\n99:59:59 C\n",
    );
    expect_marker(
        &project(one, 360010, &[(360000, "C"), (0, "A"), (10, "B")]),
        0,
        360000,
        "timestamp_limit",
    );
    expect_bytes(
        &project(RATES[0], i64::MAX, &[(600, "C"), (0, "A"), (300, "B")]),
        "00:00 A\n00:10 B\n00:20 C\n",
    );
    expect_marker(
        &project(
            RATES[0],
            i64::MAX,
            &[(i64::MAX - 1, "C"), (0, "A"), (300, "B")],
        ),
        0,
        i64::MAX - 1,
        "timestamp_limit",
    );
    expect_marker(
        &project(
            RATES[0],
            10800300,
            &[(0, "bad\n"), (1, "B"), (10800000, "C")],
        ),
        2,
        10800000,
        "timestamp_limit",
    ); // Before both emitted_gap and title checks.
}

// Catches reusing FFmetadata's i32-rate restriction, i64 frame*den overflow, and rounded seconds.
#[test]
pub fn youtube_u32_rate_components() {
    for rate in [
        Rate {
            num: 2147483648,
            den: 2147483647,
        },
        Rate {
            num: u32::MAX,
            den: u32::MAX - 1,
        },
    ] {
        expect_bytes(
            &project(rate, 33, &[(22, "C"), (0, "A"), (11, "B")]),
            "00:00 A\n00:10 B\n00:21 C\n",
        );
        expect_marker(
            &project(rate, i64::MAX, &[(0, "A"), (11, "B"), (i64::MAX - 1, "C")]),
            2,
            i64::MAX - 1,
            "timestamp_limit",
        );
    }
    let rate = Rate {
        num: 3000000001,
        den: 100000000,
    };
    expect_bytes(
        &project(rate, 903, &[(602, "C"), (0, "A"), (301, "B")]),
        "00:00 A\n00:10 B\n00:20 C\n",
    );
}

// Catches FFmetadata escaping, normalization/trim/Cf rejection, equal-title merging and backslash bans.
#[test]
pub fn youtube_titles_preserve_exact_unicode_and_punctuation() {
    let title = "café e\u{301} 😀 A\u{a0}B  =;#/% \\n literal\u{200d}\\";
    let p = project(RATES[0], 900, &[(600, "Final\\"), (0, title), (300, title)]);
    let expected = format!("00:00 {title}\n00:10 {title}\n00:20 Final\\\n");
    expect_bytes(&p, &expected);
}

// Catches forbidden-title repair, edge/control precedence, non-left-to-right scans and sorted-index errors.
#[test]
pub fn youtube_titles_reject_exact_tokens_in_order() {
    for (title, reason) in [
        ("", "blank_title"),
        (" ", "edge_whitespace"),
        (" A", "edge_whitespace"),
        ("A\u{a0}", "edge_whitespace"),
        ("\u{2003}A", "edge_whitespace"),
        ("A\n", "edge_whitespace"),
        ("A\0B", "title_control"),
        ("A\tB", "title_control"),
        ("A\rB", "title_control"),
        ("A\nB", "title_control"),
        ("A\u{85}B", "title_control"),
        ("A\u{7f}B", "title_control"),
        ("A\u{2028}B", "title_control"),
        ("A\u{2029}B", "title_control"),
        ("A<B", "title_angle"),
        ("A>B", "title_angle"),
        ("A<\0B", "title_angle"),
        ("A\0<B", "title_control"),
    ] {
        expect_marker(
            &project(RATES[0], 900, &[(600, "C"), (0, "A"), (300, title)]),
            2,
            300,
            reason,
        );
    }
    expect_marker(
        &project(RATES[0], 900, &[(600, "<later"), (0, "A"), (300, "")]),
        2,
        300,
        "blank_title",
    );
    expect_marker(
        &project(RATES[0], 900, &[(0, ""), (299, "B"), (600, "C")]),
        1,
        299,
        "emitted_gap",
    );
    expect_marker(
        &project(RATES[0], 900, &[(0, ""), (301, "B"), (600, "C")]),
        1,
        301,
        "short_interval",
    );
    let large = "😀".repeat(1024);
    expect_marker(
        &project(
            RATES[0],
            900,
            &[(0, &large), (300, &large), (600, "<invalid")],
        ),
        2,
        600,
        "title_angle",
    ); // All titles checked before output cap/emission.
}

// Catches obsolete 4-MiB/character caps, omitted timestamp/LF overhead, >= instead of >, or truncation.
#[test]
pub fn youtube_exact_5000_utf8_boundary() {
    let emoji = "😀".repeat(1024);
    let ascii = "a".repeat(882);
    let p = project(RATES[0], 900, &[(600, "C"), (0, &emoji), (300, &ascii)]);
    let expected = format!("00:00 {emoji}\n00:10 {ascii}\n00:20 C\n");
    assert_eq!(emoji.chars().count(), 1024);
    assert_eq!(emoji.len() + ascii.len() + 1 + 21, 5000);
    assert_eq!(expected.len(), 5000);
    expect_bytes(&p, &expected);
    let over = "a".repeat(883);
    let p = project(RATES[0], 900, &[(600, "C"), (0, &emoji), (300, &over)]);
    timeline::validate(&p).unwrap();
    assert_eq!(emoji.len() + over.len() + 1 + 21, 5001);
    expect_error(&p, YoutubeError::OutputLimit);
}
