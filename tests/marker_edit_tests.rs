use shotcut::timeline::*;

fn marker(at: i64, label: &str) -> Marker {
    Marker {
        at: Frame(at),
        label: label.into(),
    }
}

fn legacy_markers() -> Project {
    Project {
        notes: "unrelated project notes".into(),
        markers: vec![
            marker(90, "same"),
            marker(10, ""),
            marker(90, "same"),
            marker(90, "same"),
        ],
        ..Project::default()
    }
}

fn assert_rejected_unchanged(p: &Project, edit: Edit) {
    let before = p.clone();
    assert!(apply(p, edit).is_err());
    assert_eq!(p, &before);
}

#[test]
fn replacement_is_atomic_index_preserving() {
    let p = legacy_markers();
    let before = p.clone();
    let replacement = marker(5, "renamed and moved");
    let q = apply(
        &p,
        Edit::UpdateMarker {
            index: 2,
            replacement: replacement.clone(),
        },
    )
    .unwrap();
    let mut expected = before.clone();
    expected.markers[2] = replacement;
    assert_eq!(q, expected, "replace only the original vector slot");
    assert_eq!(p, before, "apply must not mutate its input");

    for index in [p.markers.len(), usize::MAX] {
        assert_rejected_unchanged(
            &p,
            Edit::UpdateMarker {
                index,
                replacement: marker(0, "valid"),
            },
        );
    }
    assert_rejected_unchanged(
        &p,
        Edit::UpdateMarker {
            index: 2,
            replacement: marker(-1, "negative"),
        },
    );
    let mut invalid_source = p.clone();
    invalid_source.profile.width = 17;
    assert_rejected_unchanged(
        &invalid_source,
        Edit::UpdateMarker {
            index: 2,
            replacement: marker(0, "valid"),
        },
    );
    let mut invalid_source = p.clone();
    invalid_source.markers[2].at = Frame(-1);
    assert_rejected_unchanged(
        &invalid_source,
        Edit::UpdateMarker {
            index: 2,
            replacement: marker(0, "cannot repair invalid input"),
        },
    );
    assert_rejected_unchanged(
        &Project::default(),
        Edit::UpdateMarker {
            index: 0,
            replacement: marker(0, "no row"),
        },
    );
}

#[test]
fn marker_scalar_boundaries() {
    let p = legacy_markers();
    let label = "🎬".repeat(1024);
    assert_eq!(label.chars().count(), 1024);
    assert_eq!(label.len(), 4096);
    let q = apply(
        &p,
        Edit::UpdateMarker {
            index: 1,
            replacement: marker(10, &label),
        },
    )
    .unwrap();
    assert_eq!(
        q.markers[1].label, label,
        "1024 multibyte scalars are legal"
    );
    assert_rejected_unchanged(
        &q,
        Edit::UpdateMarker {
            index: 1,
            replacement: marker(10, &"🎬".repeat(1025)),
        },
    );
}

#[test]
fn permissive_markers_add_remove_and_duration_are_preserved() {
    let p = legacy_markers();
    validate(&p).unwrap();
    assert_eq!(p.duration().unwrap(), Frame(0));
    let labels = ["", " \t\r\n\0\u{2028}\u{2029} ", "same", "東京 🎬\\"];
    for label in labels {
        let replacement = marker(i64::MAX, label);
        let q = apply(
            &p,
            Edit::UpdateMarker {
                index: 1,
                replacement: replacement.clone(),
            },
        )
        .unwrap();
        assert_eq!(q.markers[1], replacement);
        assert_eq!(q.markers[0], p.markers[0]);
        assert_eq!(q.markers[2..], p.markers[2..]);
        assert_eq!(q.duration().unwrap(), Frame(0));
    }
    let q = apply(
        &p,
        Edit::AddMarker {
            marker: p.markers[0].clone(),
        },
    )
    .unwrap();
    assert_eq!(&q.markers[..p.markers.len()], &p.markers);
    assert_eq!(q.markers.last(), p.markers.first());
    assert_eq!(apply(&q, Edit::RemoveMarker { index: 4 }).unwrap(), p);
    assert_rejected_unchanged(&p, Edit::RemoveMarker { index: usize::MAX });
}

#[test]
fn marker_only_profile_change_requires_explicit_retiming() {
    let p = legacy_markers();
    let q = apply(
        &p,
        Edit::UpdateMarker {
            index: 0,
            replacement: marker(300, "frame-grid position"),
        },
    )
    .unwrap();
    assert_eq!(q.markers[0].at, Frame(300));
    let before = q.clone();
    let mut profile = q.profile.clone();
    profile.frame_rate = Rate::new(24000, 1001).unwrap();
    assert!(matches!(
        apply(&q, Edit::SetProfile { profile }),
        Err(Error::Unsupported(_))
    ));
    assert_eq!(
        q, before,
        "rejected FPS changes preserve the entire project"
    );
    assert_eq!(q.profile, before.profile);
    assert_eq!(
        q.markers, before.markers,
        "marker frames must not be retimed"
    );
    assert_eq!(q.markers[0].at, Frame(300));
    assert_eq!(q.duration().unwrap(), Frame(0));
}

#[test]
fn unchanged_replacement_is_an_equal_project() {
    let p = legacy_markers();
    let q = apply(
        &p,
        Edit::UpdateMarker {
            index: 2,
            replacement: p.markers[2].clone(),
        },
    )
    .unwrap();
    assert_eq!(q, p);
}

#[test]
fn batched_replacements_validate_each_member_atomically() {
    let p = legacy_markers();
    for edits in [
        vec![
            Edit::UpdateMarker {
                index: 0,
                replacement: marker(1, "first"),
            },
            Edit::UpdateMarker {
                index: 4,
                replacement: marker(2, "bad index"),
            },
        ],
        vec![
            Edit::UpdateMarker {
                index: 0,
                replacement: marker(-1, "invalid intermediate"),
            },
            Edit::UpdateMarker {
                index: 0,
                replacement: marker(0, "would repair"),
            },
        ],
    ] {
        assert_rejected_unchanged(&p, Edit::Batch(edits));
    }
    let q = apply(
        &p,
        Edit::Batch(vec![
            Edit::UpdateMarker {
                index: 0,
                replacement: marker(1, "first"),
            },
            Edit::UpdateMarker {
                index: 2,
                replacement: marker(2, "second"),
            },
        ]),
    )
    .unwrap();
    let mut expected = p.clone();
    expected.markers[0] = marker(1, "first");
    expected.markers[2] = marker(2, "second");
    assert_eq!(q, expected);
}

#[test]
fn marker_count_limit_is_unchanged_by_replacement() {
    let mut p = Project {
        markers: vec![marker(0, ""); 4096],
        ..Project::default()
    };
    validate(&p).unwrap();
    let q = apply(
        &p,
        Edit::UpdateMarker {
            index: 4095,
            replacement: marker(i64::MAX, "last"),
        },
    )
    .unwrap();
    assert_eq!(q.markers.len(), 4096);
    assert_eq!(q.markers[4095], marker(i64::MAX, "last"));
    assert_rejected_unchanged(
        &q,
        Edit::AddMarker {
            marker: marker(0, "overflow"),
        },
    );
    p.markers.push(marker(0, "overflow"));
    assert_rejected_unchanged(
        &p,
        Edit::UpdateMarker {
            index: 0,
            replacement: marker(0, "valid replacement"),
        },
    );
}
