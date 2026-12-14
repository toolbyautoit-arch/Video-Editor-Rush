use shotcut::subtitle_search::{Error, Match, find};
use shotcut::timeline::{self, Frame, Marker, Project, SubtitleCue, SubtitleTrack, TextStyle};

fn cue(id: &str, start: i64, end: i64, text: &str) -> SubtitleCue {
    SubtitleCue {
        id: id.into(),
        start: Frame(start),
        end: Frame(end),
        text: text.into(),
        style: TextStyle::default(),
    }
}

fn track(id: &str, hidden: bool, locked: bool, cues: Vec<SubtitleCue>) -> SubtitleTrack {
    SubtitleTrack {
        id: id.into(),
        name: "Captions".into(),
        hidden,
        locked,
        cues,
    }
}

fn text_project(text: &str) -> Project {
    let project = Project {
        subtitle_tracks: vec![track(
            "captions",
            false,
            false,
            vec![cue("cue", 0, 30, text)],
        )],
        ..Project::default()
    };
    timeline::validate(&project).expect("search fixture must be a valid canonical timeline");
    project
}

fn expected(track_id: &str, cue_id: &str, start: i64, end: i64) -> Match {
    Match {
        track_id: track_id.into(),
        cue_id: cue_id.into(),
        start: Frame(start),
        end: Frame(end),
    }
}

fn find_unchanged(project: &Project, query: &str, match_case: bool) -> Result<Vec<Match>, Error> {
    let before = project.clone();
    let result = find(project, query, match_case);
    assert_eq!(
        *project, before,
        "search must never mutate any canonical project field"
    );
    result
}

#[test]
fn public_result_and_error_traits() {
    fn match_traits<T: Clone + std::fmt::Debug + PartialEq + Eq>() {}
    fn error_traits<T: std::error::Error>() {}
    match_traits::<Match>();
    error_traits::<Error>();
    let result = expected("track", "cue", 1, 2);
    assert_eq!(result.clone(), result);
}

#[test]
fn all_tracks_order_and_identity() {
    // Vector order deliberately disagrees with time, IDs and end times. Every
    // matching cue is distinct, even at equal starts and with duplicate text.
    let project = Project {
        subtitle_tracks: vec![
            track(
                "z-hidden-locked",
                true,
                true,
                vec![
                    cue("late", 90, 110, "needle needle"),
                    cue("z-first-tie", 10, 18, "needle"),
                    cue("early-overlap", 3, 12, "needle"),
                    cue("a-second-tie", 10, 16, "needle"),
                    cue("not-a-match", 0, 4, "unrelated"),
                ],
            ),
            track(
                "a-visible",
                false,
                false,
                vec![
                    cue("visible-tie", 10, 99, "needle"),
                    cue("visible-earlier", 7, 15, "needle"),
                    cue("visible-late", 95, 120, "needle"),
                ],
            ),
            track("empty", false, false, vec![]),
            track(
                "m-hidden",
                true,
                false,
                vec![cue("hidden-tie", 10, 13, "needle")],
            ),
            track(
                "b-locked",
                false,
                true,
                vec![cue("locked-tie", 10, 12, "needle")],
            ),
        ],
        notes: "unrelated canonical data must also remain unchanged".into(),
        ..Project::default()
    };
    timeline::validate(&project).unwrap();
    let want = vec![
        expected("z-hidden-locked", "early-overlap", 3, 12),
        expected("a-visible", "visible-earlier", 7, 15),
        expected("z-hidden-locked", "z-first-tie", 10, 18),
        expected("z-hidden-locked", "a-second-tie", 10, 16),
        expected("a-visible", "visible-tie", 10, 99),
        expected("m-hidden", "hidden-tie", 10, 13),
        expected("b-locked", "locked-tie", 10, 12),
        expected("z-hidden-locked", "late", 90, 110),
        expected("a-visible", "visible-late", 95, 120),
    ];
    assert_eq!(find_unchanged(&project, "needle", false).unwrap(), want);
    assert_eq!(find_unchanged(&project, "needle", true).unwrap(), want);
}

#[test]
fn literal_unicode_rules() {
    // Each row would catch a particular unwanted transformation: full folding,
    // normalization, regex interpretation, trimming, or whitespace collapsing.
    let cases = [
        ("Mixed CASE", "mixed case", false, true),
        ("Mixed CASE", "MIXED CASE", false, true),
        ("Mixed CASE", "mixed case", true, false),
        ("Mixed CASE", "Mixed CASE", true, true),
        (
            "A\u{4e16}\u{754c}\u{1f642}B",
            "\u{4e16}\u{754c}\u{1f642}",
            false,
            true,
        ),
        (
            "A\u{4e16}\u{754c}\u{1f642}B",
            "\u{4e16}\u{754c}\u{1f642}",
            true,
            true,
        ),
        (
            "\u{4e16}\u{754c}\u{1f642}",
            "\u{4e16}\u{754c}\u{1f643}",
            false,
            false,
        ),
        ("Stra\u{df}e", "STRASSE", false, false),
        ("ss", "\u{df}", false, false),
        ("\u{1e9e}", "\u{df}", false, true),
        ("\u{1e9e}", "\u{df}", true, false),
        ("\u{3c2}", "\u{3c3}", false, false),
        ("\u{e9}", "e\u{301}", false, false),
        ("e\u{301}", "\u{e9}", false, false),
        ("\u{e9}", "e\u{301}", true, false),
        ("\u{130}", "i\u{307}", false, true),
        ("i\u{307}", "\u{130}", false, true),
        ("\u{130}", "i", false, true),
        ("\u{130}", "i\u{307}", true, false),
        ("I", "\u{131}", false, false),
        ("abc", "a.c", false, false),
        ("a.c [x]+ $^", "[x]+", true, true),
        ("a.c", ".", true, true),
        ("Alpha", " Alpha", false, false),
        ("Alpha", "Alpha ", false, false),
        ("Alpha  Beta", "Alpha Beta", false, false),
        ("Alpha Beta", "Alpha  Beta", false, false),
        (
            "  Alpha\tBeta\nGamma  delta  ",
            "  Alpha\tBeta\nGamma  delta  ",
            true,
            true,
        ),
        ("Alpha\tBeta\nGamma", "alpha\tbeta\ngamma", false, true),
        ("Alpha\tBeta\nGamma", "Alpha Beta\nGamma", false, false),
        ("Alpha\tBeta\nGamma", "Beta Gamma", false, false),
        ("a\tb\nc  d", "\t", false, true),
        ("a\tb\nc  d", "\n", true, true),
        ("a\tb\nc  d", "  ", true, true),
    ];
    for (text, query, match_case, should_match) in cases {
        let project = text_project(text);
        let want = if should_match {
            vec![expected("captions", "cue", 0, 30)]
        } else {
            vec![]
        };
        assert_eq!(
            find_unchanged(&project, query, match_case).unwrap(),
            want,
            "text={text:?}, query={query:?}, match_case={match_case}",
        );
    }
}

#[test]
fn only_committed_cue_text_is_searchable() {
    let mut project = text_project("committed caption");
    project.subtitle_tracks[0].id = "metadata-track".into();
    project.subtitle_tracks[0].name = "metadata track name".into();
    project.subtitle_tracks[0].cues[0].id = "metadata-cue".into();
    project.tracks[0].name = "metadata media track".into();
    project.notes = "metadata project notes".into();
    project.markers.push(Marker {
        at: Frame(0),
        label: "metadata marker".into(),
    });
    timeline::validate(&project).unwrap();
    for match_case in [false, true] {
        for query in ["metadata", "Sans", "BottomCenter"] {
            assert!(
                find_unchanged(&project, query, match_case)
                    .unwrap()
                    .is_empty()
            );
        }
        assert_eq!(
            find_unchanged(&project, "committed caption", match_case).unwrap(),
            vec![expected("metadata-track", "metadata-cue", 0, 30)],
        );
    }
}

#[test]
fn query_scalar_limit_and_errors() {
    let accepted = "\u{1f642}".repeat(1024);
    let rejected = "\u{1f642}".repeat(1025);
    assert_eq!(accepted.chars().count(), 1024);
    assert_eq!(accepted.len(), 4096);
    let project = text_project(&rejected);
    for match_case in [false, true] {
        assert_eq!(
            find_unchanged(&project, &accepted, match_case).unwrap(),
            vec![expected("captions", "cue", 0, 30)],
        );
        let error = find_unchanged(&project, &rejected, match_case).unwrap_err();
        assert_eq!(error.to_string(), "Query exceeds 1024 Unicode characters.");
        assert!(matches!(
            error,
            Error::QueryTooLong {
                limit: 1024,
                actual: 1025
            }
        ));
    }
    // An empty corpus still rejects an over-limit query.
    assert!(matches!(
        find_unchanged(&Project::default(), &rejected, false),
        Err(Error::QueryTooLong {
            limit: 1024,
            actual: 1025
        }),
    ));
}

#[test]
fn scalar_limit_is_checked_before_lowercase_expansion_not_by_graphemes() {
    let expanding = "\u{130}".repeat(1024);
    assert_eq!(expanding.to_lowercase().chars().count(), 2048);
    let project = text_project(&expanding);
    assert_eq!(
        find_unchanged(&project, &expanding, false).unwrap(),
        vec![expected("captions", "cue", 0, 30)],
    );
    let decomposed = "e\u{301}".repeat(512);
    assert_eq!(decomposed.chars().count(), 1024);
    let project = text_project(&decomposed);
    assert_eq!(
        find_unchanged(&project, &decomposed, true).unwrap(),
        vec![expected("captions", "cue", 0, 30)],
    );
    let too_many_scalars = format!("{decomposed}\u{301}");
    assert!(matches!(
        find_unchanged(&project, &too_many_scalars, false),
        Err(Error::QueryTooLong {
            limit: 1024,
            actual: 1025
        }),
    ));
}

#[test]
fn empty_query_and_no_match_return_zero_not_match_all() {
    for project in [Project::default(), text_project("caption text")] {
        timeline::validate(&project).unwrap();
        for query in ["", "does not occur"] {
            for match_case in [false, true] {
                assert!(
                    find_unchanged(&project, query, match_case)
                        .unwrap()
                        .is_empty()
                );
            }
        }
    }
}

#[test]
fn project_validation_errors_are_preserved_before_empty_query() {
    let base = text_project("caption text");
    let mut duplicate_track = base.clone();
    duplicate_track
        .subtitle_tracks
        .push(base.subtitle_tracks[0].clone());
    let mut duplicate_cue = base.clone();
    duplicate_cue.subtitle_tracks[0]
        .cues
        .push(base.subtitle_tracks[0].cues[0].clone());
    let mut cross_track_duplicate_cue = base.clone();
    cross_track_duplicate_cue.subtitle_tracks.push(track(
        "another-track",
        false,
        false,
        vec![base.subtitle_tracks[0].cues[0].clone()],
    ));
    let mut negative_start = base.clone();
    negative_start.subtitle_tracks[0].cues[0].start = Frame(-1);
    let mut empty_timing = base.clone();
    empty_timing.subtitle_tracks[0].cues[0].end = Frame(0);
    let mut reversed_timing = base.clone();
    reversed_timing.subtitle_tracks[0].cues[0].start = Frame(31);
    let mut invalid_profile = base.clone();
    invalid_profile.profile.width = 15;
    let mut invalid_style = base.clone();
    invalid_style.subtitle_tracks[0].cues[0].style.font_size = 7;
    let mut invalid_control = base;
    invalid_control.subtitle_tracks[0].cues[0].text = "not\rcanonical".into();
    for project in [
        duplicate_track,
        duplicate_cue,
        cross_track_duplicate_cue,
        negative_start,
        empty_timing,
        reversed_timing,
        invalid_profile,
        invalid_style,
        invalid_control,
    ] {
        let canonical_error = timeline::validate(&project).unwrap_err();
        for query in ["", "not present", "caption"] {
            for match_case in [false, true] {
                match find_unchanged(&project, query, match_case) {
                    Err(Error::Project(error)) => assert_eq!(error, canonical_error),
                    other => panic!("expected preserved {canonical_error:?}, got {other:?}"),
                }
            }
        }
        for match_case in [false, true] {
            assert!(
                matches!(
                    find_unchanged(&project, &"\u{1f642}".repeat(1025), match_case),
                    Err(Error::QueryTooLong {
                        limit: 1024,
                        actual: 1025
                    }),
                ),
                "query length must be validated before the project"
            );
        }
    }
}

#[test]
fn subtitle_only_project_preserves_near_i64_max_frames_exactly() {
    let mut project = text_project("last caption");
    project.tracks.clear();
    project.subtitle_tracks[0].cues[0].start = Frame(i64::MAX - 1);
    project.subtitle_tracks[0].cues[0].end = Frame(i64::MAX);
    timeline::validate(&project).unwrap();
    assert_eq!(
        find_unchanged(&project, "caption", false).unwrap(),
        vec![expected("captions", "cue", i64::MAX - 1, i64::MAX)],
    );
}
