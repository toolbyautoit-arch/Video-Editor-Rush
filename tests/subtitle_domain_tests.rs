use shotcut::timeline::*;
fn caption_project() -> Project {
    let mut json = serde_json::to_value(Project::default()).unwrap();
    json["subtitle_tracks"] = serde_json::json!([{"id":"sub","name":"Captions","hidden":true,"locked":false,"cues":[{"id":"cue","start":3,"end":70,"text":"Hello \u{4e16}\u{754c}","style":{}}]}]);
    serde_json::from_value(json).unwrap()
}
#[test]
fn hidden_subtitle_extends_duration() {
    assert_eq!(caption_project().duration().unwrap(), Frame(70));
}
#[test]
fn caption_only_project_rejects_fps_change() {
    let p = caption_project();
    let mut profile = p.profile.clone();
    profile.frame_rate = Rate::new(24, 1).unwrap();
    assert!(apply(&p, Edit::SetProfile { profile }).is_err());
}
fn cue(id: &str, start: i64, end: i64, text: &str) -> SubtitleCue {
    SubtitleCue {
        id: id.into(),
        start: Frame(start),
        end: Frame(end),
        text: text.into(),
        style: TextStyle::default(),
    }
}
fn with_track() -> Project {
    apply(
        &Project::default(),
        Edit::AddSubtitleTrack {
            track: SubtitleTrack::new("s", "Subtitles"),
            index: 0,
        },
    )
    .unwrap()
}
#[test]
fn subtitle_edits_normalize_split_preserve_identity_and_obey_locks() {
    let p = with_track();
    let p = apply(
        &p,
        Edit::AddSubtitle {
            track: "s".into(),
            cue: cue("one", 2, 12, "a\r\nb\rc"),
        },
    )
    .unwrap();
    assert_eq!(p.find_subtitle("one").unwrap().1.text, "a\nb\nc");
    let p = apply(
        &p,
        Edit::SplitSubtitle {
            cue: "one".into(),
            at: Frame(7),
            right_id: "two".into(),
        },
    )
    .unwrap();
    assert_eq!(p.find_subtitle("one").unwrap().1.end, Frame(7));
    assert_eq!(p.find_subtitle("two").unwrap().1.start, Frame(7));
    let p = apply(
        &p,
        Edit::UpdateSubtitle {
            cue: "two".into(),
            replacement: cue("two", 6, 15, "replacement"),
        },
    )
    .unwrap();
    let locked = apply(
        &p,
        Edit::SetSubtitleTrackFlags {
            track: "s".into(),
            hidden: true,
            locked: true,
        },
    )
    .unwrap();
    for edit in [
        Edit::RemoveSubtitle { cue: "one".into() },
        Edit::RemoveSubtitleTrack { track: "s".into() },
        Edit::RenameSubtitleTrack {
            track: "s".into(),
            name: "x".into(),
        },
        Edit::ReorderSubtitleTrack {
            track: "s".into(),
            to: 0,
        },
        Edit::ImportSubtitles {
            track: "s".into(),
            cues: vec![cue("three", 0, 5, "three")],
        },
    ] {
        assert!(matches!(apply(&locked, edit), Err(Error::Locked(_))));
    }
    assert_eq!(locked.duration().unwrap(), Frame(15));
    let p = apply(
        &locked,
        Edit::SetSubtitleTrackFlags {
            track: "s".into(),
            hidden: false,
            locked: false,
        },
    )
    .unwrap();
    let p = apply(&p, Edit::RemoveSubtitle { cue: "one".into() }).unwrap();
    assert!(p.find_subtitle("one").is_none());
}
#[test]
fn subtitle_validation_limits_and_atomic_import() {
    let p = with_track();
    for text in [" ", "\0", "a\u{0001}", "\t\n"] {
        assert!(
            apply(
                &p,
                Edit::AddSubtitle {
                    track: "s".into(),
                    cue: cue("x", 0, 5, text)
                }
            )
            .is_err()
        );
    }
    for text in ["x".repeat(8193), "x\n".repeat(64)] {
        assert!(
            apply(
                &p,
                Edit::AddSubtitle {
                    track: "s".into(),
                    cue: cue("x", 0, 5, &text)
                }
            )
            .is_err()
        );
    }
    let mut c = cue("x", 0, 5, "okay");
    c.style.font_size = 7;
    assert!(
        apply(
            &p,
            Edit::AddSubtitle {
                track: "s".into(),
                cue: c
            }
        )
        .is_err()
    );
    assert!(
        apply(
            &p,
            Edit::ImportSubtitles {
                track: "s".into(),
                cues: vec![cue("x", 0, 5, "x"), cue("x", 2, 6, "duplicate")]
            }
        )
        .is_err()
    );
    assert!(p.subtitle_track("s").unwrap().cues.is_empty());
    let mut raw = p.clone();
    raw.subtitle_tracks[0].cues.push(cue("x", 0, 5, "a\rb"));
    assert!(validate(&raw).is_err());
    let p = apply(
        &p,
        Edit::ImportSubtitles {
            track: "s".into(),
            cues: vec![cue("x", 0, 5, "x"), cue("y", 2, 6, "overlap")],
        },
    )
    .unwrap();
    assert_eq!(p.subtitle_track("s").unwrap().cues.len(), 2);
}
#[test]
fn locked_subtitle_flags_cannot_hide_without_explicit_unlock() {
    let p = apply(
        &with_track(),
        Edit::SetSubtitleTrackFlags {
            track: "s".into(),
            hidden: false,
            locked: true,
        },
    )
    .unwrap();
    assert!(matches!(
        apply(
            &p,
            Edit::SetSubtitleTrackFlags {
                track: "s".into(),
                hidden: true,
                locked: true
            }
        ),
        Err(Error::Locked(_))
    ));
    assert!(
        apply(
            &p,
            Edit::SetSubtitleTrackFlags {
                track: "s".into(),
                hidden: true,
                locked: false
            }
        )
        .is_ok()
    );
}
#[test]
fn all_subtitle_limits_and_identity_time_guards_are_enforced() {
    let p = with_track();
    for mut c in [
        cue("negative", -1, 5, "x"),
        cue("empty", 5, 5, "x"),
        cue("backwards", 5, 3, "x"),
        cue("style", 0, 5, "x"),
    ] {
        if c.id == "style" {
            c.style.outline_width = 17;
        }
        assert!(
            apply(
                &p,
                Edit::AddSubtitle {
                    track: "s".into(),
                    cue: c
                }
            )
            .is_err()
        );
    }
    let mut many = p.clone();
    many.subtitle_tracks[0].cues = (0..4097)
        .map(|i| cue(&format!("c{i}"), 0, 1, "x"))
        .collect();
    assert!(matches!(validate(&many), Err(Error::Limit(_))));
    let mut big = p.clone();
    big.subtitle_tracks[0].cues = (0..513)
        .map(|i| cue(&format!("c{i}"), 0, 1, &"x".repeat(8192)))
        .collect();
    assert!(matches!(validate(&big), Err(Error::Limit(_))));
    let mut tracks = p.clone();
    tracks.subtitle_tracks = (0..17)
        .map(|i| SubtitleTrack::new(format!("s{i}"), "Subs"))
        .collect();
    assert!(matches!(validate(&tracks), Err(Error::Limit(_))));
    let p = apply(
        &p,
        Edit::AddSubtitle {
            track: "s".into(),
            cue: cue("x", 0, 5, "x"),
        },
    )
    .unwrap();
    assert!(
        apply(
            &p,
            Edit::UpdateSubtitle {
                cue: "x".into(),
                replacement: cue("other", 0, 5, "x")
            }
        )
        .is_err()
    );
    assert!(
        apply(
            &p,
            Edit::SplitSubtitle {
                cue: "x".into(),
                at: Frame(0),
                right_id: "right".into()
            }
        )
        .is_err()
    );
}
