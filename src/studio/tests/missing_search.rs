use super::*;
use std::collections::BTreeSet;

fn ready() -> (Studio, Receiver<Job>, Vec<AssetId>) {
    let (mut s, rx) = queued();
    s.tools = Some(Toolchain {
        ffmpeg: "unused".into(),
        ffprobe: "unused".into(),
    });
    let ids: Vec<_> = ["a", "b", "untouched"]
        .map(|id| AssetId::new(id).unwrap())
        .into();
    for id in &ids {
        s.project.assets.insert(id.clone(), asset());
    }
    s.project.notes = "full project data must survive".into();
    s.project.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: ids[0].clone(),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(30),
        speed: Rate { num: 1, den: 1 },
        effects: Effects::neutral(Frame(30)),
    });
    s.saved_project = s.project.clone();
    s.selected = Some(Selection {
        track: s.project.tracks[0].id.clone(),
        clip: "clip".into(),
    });
    s.playhead = 7;
    (s, rx, ids)
}
fn outcome(j: &Job, project: Project, eligible: &[AssetId], report: MissingSearchReport) -> Done {
    let Work::MissingSearch { base, .. } = &j.work else {
        panic!("search job")
    };
    Done::MissingSearch {
        base: base.clone(),
        result: Ok(MissingSearched {
            project,
            missing: vec!["new diagnostic".into()],
            eligible: eligible.iter().cloned().collect(),
            report,
        }),
    }
}
fn changed(s: &Studio, ids: &[AssetId]) -> Project {
    let mut p = s.project.clone();
    for id in ids {
        p.assets.get_mut(id).unwrap().path = "found/clip.mp4".into();
    }
    p
}
fn seed() -> PreviewFrame {
    PreviewFrame {
        width: 1,
        height: 1,
        rgba: vec![255; 4],
    }
}

#[test]
fn two_ids_paths_only_one_history_and_historical_diagnostics() {
    let (mut s, rx, ids) = ready();
    s.missing = vec!["old".into(), "old".into()];
    let before = s.project.clone();
    let selection = s.selected.clone();
    s.relink_missing("folder".into());
    assert!(s.missing_searching() && s.relinking());
    let j = rx.try_recv().unwrap();
    let expected = changed(&s, &ids[..2]);
    s.tools = None;
    s.preview = Some(seed());
    let old_request = s.request;
    reply(
        &s,
        &j,
        outcome(
            &j,
            expected.clone(),
            &ids[..2],
            MissingSearchReport {
                matched: 2,
                skipped_links: 3,
                ..Default::default()
            },
        ),
    );
    s.poll();
    assert_eq!(s.project, expected);
    assert_eq!(s.undo.len(), 1);
    assert_eq!(s.revision, 1);
    assert!(s.dirty && s.preview.is_none() && !s.relinking());
    assert_eq!(s.selected, selection);
    assert_eq!(s.playhead, 7);
    assert_eq!(s.missing_search_report().unwrap().matched, 2);
    assert_eq!(s.missing_search_report().unwrap().skipped_links, 3);
    s.preview_slot.0.lock().unwrap().completed = Some(PreviewReply {
        generation: j.generation,
        revision: j.revision,
        request: old_request,
        result: Ok(seed()),
    });
    s.poll();
    assert!(s.preview.is_none());
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(s.missing, vec![PathBuf::from("old"); 2]);
    assert!(!s.dirty && s.missing_search_report().is_none());
    s.redo();
    assert_eq!(s.project, expected);
    assert_eq!(s.missing, vec![PathBuf::from("new diagnostic")]);
}
#[test]
fn no_op_installs_report_only_preserving_all_observations_and_redo() {
    let (mut s, rx, ids) = ready();
    s.edit(Edit::SetNotes {
        notes: "redo branch".into(),
    });
    s.undo();
    s.missing = vec!["historical".into()];
    s.preview = Some(seed());
    let revision = s.revision;
    let preview_revision = s.preview_revision;
    let undo = s.undo.len();
    let redo = s.redo.len();
    let before = s.project.clone();
    s.relink_missing("folder".into());
    let j = rx.try_recv().unwrap();
    let report = MissingSearchReport {
        ambiguous: 1,
        not_found: 1,
        incompatible: 1,
        ..Default::default()
    };
    reply(&s, &j, outcome(&j, before.clone(), &ids, report.clone()));
    s.poll();
    assert_eq!(s.project, before);
    assert_eq!(s.revision, revision);
    assert_eq!(s.undo.len(), undo);
    assert_eq!(s.redo.len(), redo);
    assert_eq!(s.missing, vec![PathBuf::from("historical")]);
    assert!(s.preview.is_some());
    assert_eq!(s.preview_revision, preview_revision);
    assert!(!s.dirty);
    assert_eq!(s.missing_search_report(), Some(&report));
}
#[test]
fn forged_non_path_unknown_ineligible_counts_and_overflow_are_rejected() {
    for mode in 0..9 {
        let (mut s, rx, ids) = ready();
        let before = s.project.clone();
        s.relink_missing("folder".into());
        let j = rx.try_recv().unwrap();
        let mut p = changed(&s, &ids[..1]);
        let mut eligible: BTreeSet<_> = ids[..1].iter().cloned().collect();
        let mut report = MissingSearchReport {
            matched: 1,
            ..Default::default()
        };
        match mode {
            0 => p.notes.push_str("forged"),
            1 => p.assets.get_mut(&ids[0]).unwrap().duration.0 += 1,
            2 => {
                eligible.clear();
            }
            3 => {
                eligible.insert(AssetId::new("unknown").unwrap());
                report.not_found = 1;
            }
            4 => report.matched = 0,
            5 => report.not_found = 1,
            6 => report.ambiguous = usize::MAX,
            7 => {
                p.assets.remove(&ids[2]);
            }
            _ => {
                p.assets.get_mut(&ids[2]).unwrap().path = "forged".into();
                report.matched = 2;
            }
        }
        let Work::MissingSearch { base, .. } = &j.work else {
            panic!()
        };
        reply(
            &s,
            &j,
            Done::MissingSearch {
                base: base.clone(),
                result: Ok(MissingSearched {
                    project: p,
                    missing: vec![],
                    eligible,
                    report,
                }),
            },
        );
        s.poll();
        assert_eq!(s.project, before, "mode {mode}");
        assert_eq!(s.revision, 0, "mode {mode}");
        assert!(!s.can_undo() && !s.dirty && !s.missing_searching());
        assert!(s.missing_search_report().is_none());
    }
}
#[test]
fn precise_stamps_base_full_project_token_and_operational_guards() {
    for mode in 0..9 {
        let (mut s, rx, ids) = ready();
        s.relink_missing("folder".into());
        let j = rx.try_recv().unwrap();
        let mut done = outcome(
            &j,
            changed(&s, &ids[..1]),
            &ids[..1],
            MissingSearchReport {
                matched: 1,
                ..Default::default()
            },
        );
        let mut generation = j.generation;
        let mut revision = j.revision;
        let mut ticket = j.ticket;
        match mode {
            0 => generation += 1,
            1 => revision += 1,
            2 => ticket += 1,
            3 => {
                let Done::MissingSearch { base, .. } = &mut done else {
                    panic!()
                };
                *base = "forged".into();
            }
            4 => s.base_dir = "changed".into(),
            5 => s.project.notes.push_str("public mutation without revision"),
            6 => s.pending_search.as_ref().unwrap().cancel.cancel(),
            7 => s.saving = true,
            _ => s.exporting = true,
        }
        let before = s.project.clone();
        let status = s.status.clone();
        s.accept_reply(Reply {
            generation,
            revision,
            ticket,
            done,
        });
        assert_eq!(s.project, before, "mode {mode}");
        assert!(!s.can_undo() && !s.dirty);
        if mode < 3 {
            assert!(s.missing_searching());
            assert_eq!(s.status, status);
        }
    }
}
#[test]
fn explicit_cancel_and_old_ack_cannot_clear_new_ticket_or_success_report() {
    let (mut s, rx, ids) = ready();
    s.relink_missing("first".into());
    let old = rx.try_recv().unwrap();
    let Work::MissingSearch { cancel, .. } = &old.work else {
        panic!()
    };
    s.cancel_missing_search();
    assert!(cancel.is_cancelled());
    assert!(!s.missing_searching());
    assert!(s.status.contains("cancelled"));
    assert!(s.missing_search_report().is_none());
    s.relink_missing("second".into());
    let new = rx.try_recv().unwrap();
    let status = s.status.clone();
    reply(
        &s,
        &old,
        Done::MissingSearch {
            base: s.base_dir.clone(),
            result: Err("old failure".into()),
        },
    );
    s.poll();
    assert!(s.missing_searching());
    assert_eq!(s.status, status);
    let report = MissingSearchReport {
        not_found: 3,
        ..Default::default()
    };
    reply(
        &s,
        &new,
        outcome(&new, s.project.clone(), &ids, report.clone()),
    );
    s.poll();
    let status = s.status.clone();
    reply(
        &s,
        &old,
        Done::MissingSearch {
            base: s.base_dir.clone(),
            result: Err("late".into()),
        },
    );
    s.poll();
    assert_eq!(s.status, status);
    assert_eq!(s.missing_search_report(), Some(&report));
}
#[test]
fn changed_new_open_drop_cancel_but_selection_seek_do_not() {
    for mode in 0..4 {
        let (mut s, rx, _) = ready();
        s.relink_missing("folder".into());
        let j = rx.try_recv().unwrap();
        let Work::MissingSearch { cancel, .. } = &j.work else {
            panic!()
        };
        s.select(None);
        s.seek(3);
        assert!(!cancel.is_cancelled());
        match mode {
            0 => s.edit(Edit::SetNotes {
                notes: "changed".into(),
            }),
            1 => s.new_project(),
            2 => s.open("new.json".into()),
            _ => {
                drop(s);
                assert!(cancel.is_cancelled());
                continue;
            }
        }
        assert!(cancel.is_cancelled());
        assert!(!s.missing_searching());
    }
}
#[test]
fn reciprocal_manual_save_export_guards_and_failure_retry() {
    for mode in 0..5 {
        let (mut s, rx, ids) = ready();
        match mode {
            0 => s.tools = None,
            1 => s.saving = true,
            2 => s.exporting = true,
            3 => {
                s.relink(ids[0].clone(), "manual".into());
                rx.try_recv().unwrap();
            }
            _ => {
                s.relink_missing("first".into());
                rx.try_recv().unwrap();
            }
        }
        s.relink_missing("folder".into());
        assert!(rx.try_recv().is_err());
        assert_eq!(s.missing_searching(), mode == 4);
    }
    let (mut s, rx, ids) = ready();
    s.relink_missing("folder".into());
    let j = rx.try_recv().unwrap();
    s.save("save.json".into());
    s.export("export.mp4".into());
    s.relink(ids[0].clone(), "manual".into());
    assert!(rx.try_recv().is_err());
    assert!(!s.saving && !s.exporting);
    reply(
        &s,
        &j,
        Done::MissingSearch {
            base: s.base_dir.clone(),
            result: Err("probe failed".into()),
        },
    );
    s.poll();
    assert!(!s.relinking());
    assert!(s.status.contains("probe failed"));
    s.relink_missing("retry".into());
    assert!(rx.try_recv().is_ok());
    assert!(s.missing_searching());
}
#[test]
fn queue_full_and_disconnected_do_not_latch() {
    let (mut s, rx, _) = ready();
    for n in 0..IO_CAPACITY {
        s.import(format!("{n}.mp4").into());
    }
    s.relink_missing("folder".into());
    assert!(!s.missing_searching());
    assert!(s.status.contains("queue"));
    drop(rx);
    s.relink_missing("folder".into());
    assert!(!s.missing_searching());
}
