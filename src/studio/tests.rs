use super::*;
fn queued() -> (Studio, Receiver<Job>) {
    let mut s = Studio::new(None, ".".into());
    let (tx, rx) = mpsc::sync_channel(IO_CAPACITY);
    s.sender = Some(tx);
    (s, rx)
}
fn reply(s: &Studio, j: &Job, done: Done) {
    s.reply_sender
        .send(Reply {
            generation: j.generation,
            revision: j.revision,
            ticket: j.ticket,
            done,
        })
        .unwrap();
}
fn asset() -> Asset {
    Asset {
        path: "clip.mp4".into(),
        duration: Frame(30),
        duration_rate: Rate { num: 30, den: 1 },
        video: Some(timeline::VideoInfo {
            stream_index: 0,
            width: 160,
            height: 90,
            frame_rate: Rate { num: 30, den: 1 },
            time_base: Rate { num: 1, den: 30 },
            start_pts: 0,
        }),
        audio: None,
        still_image: false,
    }
}
#[test]
fn save_rejects_pending_import_without_losing_command() {
    let (mut s, rx) = queued();
    s.import("clip.mp4".into());
    let import = rx.try_recv().unwrap();
    let generation = s.generation.load(Ordering::Acquire);
    s.save("new.json".into());
    assert!(!s.saving);
    assert_eq!(s.generation.load(Ordering::Acquire), generation);
    assert!(rx.try_recv().is_err());
    assert!(s.status.contains("imports are pending"));
    let Work::Import { key, .. } = &import.work else {
        panic!()
    };
    reply(
        &s,
        &import,
        Done::Import {
            key: key.clone(),
            result: Ok(asset()),
        },
    );
    s.poll();
    assert_eq!(s.project.assets.len(), 1);
    assert!(s.dirty && s.can_undo());
    s.undo();
    assert!(s.project.assets.is_empty());
    s.redo();
    assert_eq!(s.project.assets.len(), 1);
}
#[test]
fn duplicate_import_and_save_are_not_enqueued() {
    let (mut s, rx) = queued();
    s.import("clip.mp4".into());
    s.import("clip.mp4".into());
    let j = rx.try_recv().unwrap();
    assert!(rx.try_recv().is_err());
    let Work::Import { key, .. } = &j.work else {
        panic!()
    };
    reply(
        &s,
        &j,
        Done::Import {
            key: key.clone(),
            result: Err("probe failure".into()),
        },
    );
    s.poll();
    assert!(!s.can_undo());
    s.save("new.json".into());
    let _save = rx.try_recv().unwrap();
    assert!(s.saving);
    s.save("other.json".into());
    s.import("other.mp4".into());
    assert!(rx.try_recv().is_err());
    assert!(s.saving);
}
#[test]
fn stale_save_clears_own_pending_but_never_replaces_current_document() {
    let (mut s, rx) = queued();
    s.save("new.json".into());
    let j = rx.try_recv().unwrap();
    s.edit(Edit::SetNotes {
        notes: "after save capture".into(),
    });
    reply(
        &s,
        &j,
        Done::Save(Ok(Saved {
            missing: vec![],
            project: Project::default(),
            base: "wrong-base".into(),
            path: "new.json".into(),
        })),
    );
    s.poll();
    assert!(!s.saving);
    assert!(s.dirty);
    assert_eq!(s.project.notes, "after save capture");
    assert_eq!(s.base_dir, PathBuf::from("."));
    assert!(s.document_path.is_none());
}
#[test]
fn old_generation_save_cannot_clear_new_save() {
    let (mut s, rx) = queued();
    s.save("old.json".into());
    let old = rx.try_recv().unwrap();
    s.new_project();
    s.save("new.json".into());
    let new = rx.try_recv().unwrap();
    reply(&s, &old, Done::Save(Err("old".into())));
    s.poll();
    assert!(s.saving);
    reply(&s, &new, Done::Save(Err("new".into())));
    s.poll();
    assert!(!s.saving);
    assert!(s.status.contains("new"));
}
#[test]
fn same_base_save_keeps_history_and_restores_clean_savepoint() {
    let (mut s, rx) = queued();
    s.edit(Edit::SetNotes {
        notes: "saved".into(),
    });
    s.save("new.json".into());
    let j = rx.try_recv().unwrap();
    reply(
        &s,
        &j,
        Done::Save(Ok(Saved {
            missing: vec![],
            project: s.project.clone(),
            base: ".".into(),
            path: "new.json".into(),
        })),
    );
    s.poll();
    assert!(!s.dirty);
    assert!(s.can_undo());
    s.undo();
    assert!(s.dirty);
    s.redo();
    assert!(!s.dirty);
}
#[test]
fn cross_base_save_clears_history_and_clipboard() {
    let (mut s, rx) = queued();
    s.edit(Edit::SetNotes {
        notes: "saved".into(),
    });
    s.clipboard = Some(Clipboard {
        clips: vec![Clip {
            id: "clip".into(),
            asset_id: AssetId::new("a").unwrap(),
            start: Frame(0),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(30),
            speed: Rate { num: 1, den: 1 },
            effects: Effects::neutral(Frame(30)),
        }],
        kind: TrackKind::Video,
    });
    s.save("new.json".into());
    let j = rx.try_recv().unwrap();
    reply(
        &s,
        &j,
        Done::Save(Ok(Saved {
            missing: vec![],
            project: s.project.clone(),
            base: "new-base".into(),
            path: "new.json".into(),
        })),
    );
    s.poll();
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
    assert!(s.clipboard.is_none());
    assert_eq!(s.base_dir, PathBuf::from("new-base"));
}
#[test]
fn import_survives_unrelated_revision_but_not_new_document() {
    let (mut s, rx) = queued();
    s.import("clip.mp4".into());
    let j = rx.try_recv().unwrap();
    s.edit(Edit::SetNotes {
        notes: "edit while probing".into(),
    });
    let Work::Import { key, .. } = &j.work else {
        panic!()
    };
    reply(
        &s,
        &j,
        Done::Import {
            key: key.clone(),
            result: Ok(asset()),
        },
    );
    s.poll();
    assert_eq!(s.project.assets.len(), 1);
    assert_eq!(s.project.notes, "edit while probing");
    s.import("other.mp4".into());
    let old = rx.try_recv().unwrap();
    s.new_project();
    let Work::Import { key, .. } = &old.work else {
        panic!()
    };
    reply(
        &s,
        &old,
        Done::Import {
            key: key.clone(),
            result: Ok(asset()),
        },
    );
    s.poll();
    assert!(s.project.assets.is_empty());
}
#[test]
fn queue_backpressure_is_visible_and_save_flag_is_not_stuck() {
    let (mut s, _rx) = queued();
    for n in 0..IO_CAPACITY {
        s.import(format!("{n}.mp4").into());
    }
    s.import("overflow.mp4".into());
    assert!(s.status.contains("queue is full"));
    assert_eq!(s.pending_imports.len(), IO_CAPACITY);
}
#[test]
fn latest_preview_rejects_old_revision_and_preserves_last_good_frame() {
    let (mut s, _rx) = queued();
    let id = AssetId::new("fixture").unwrap();
    s.project.assets.insert(id.clone(), asset());
    s.append(id);
    s.preview = Some(PreviewFrame {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 255],
    });
    let request = s.request;
    s.preview_slot.0.lock().unwrap().completed = Some(PreviewReply {
        generation: 0,
        revision: 0,
        request,
        result: Ok(PreviewFrame {
            width: 1,
            height: 1,
            rgba: vec![9, 9, 9, 255],
        }),
    });
    s.edit(Edit::SetNotes {
        notes: "invalidate".into(),
    });
    s.poll();
    assert_eq!(s.preview.as_ref().unwrap().rgba, vec![1, 2, 3, 255]);
}
#[test]
fn export_cancel_is_terminal_and_late_start_cannot_revive_it() {
    let (mut s, rx) = queued();
    s.tools = Some(Toolchain {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    });
    s.export("out.mp4".into());
    let j = rx.try_recv().unwrap();
    assert!(s.exporting);
    let Work::Export { cancel, .. } = &j.work else {
        panic!()
    };
    s.edit(Edit::SetNotes {
        notes: "cancel".into(),
    });
    assert!(cancel.is_cancelled());
    assert!(!s.exporting);
    assert_eq!(s.jobs[0].state, JobState::Cancelled);
    reply(
        &s,
        &j,
        Done::Export {
            cancel: cancel.clone(),
            result: Err("obsolete".into()),
        },
    );
    s.poll();
    assert_eq!(s.jobs[0].state, JobState::Cancelled);
}
#[test]
fn save_does_not_change_generation_or_abandon_export_preparation() {
    let (mut s, rx) = queued();
    s.tools = Some(Toolchain {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    });
    s.export("out.mp4".into());
    let j = rx.try_recv().unwrap();
    let generation = s.generation.load(Ordering::Acquire);
    s.save("new.json".into());
    assert_eq!(generation, s.generation.load(Ordering::Acquire));
    assert!(s.exporting);
    let Work::Export { cancel, .. } = &j.work else {
        panic!()
    };
    reply(
        &s,
        &j,
        Done::Export {
            cancel: cancel.clone(),
            result: Err("compile failed".into()),
        },
    );
    s.poll();
    assert!(!s.exporting);
    assert_eq!(s.jobs[0].state, JobState::Failed);
}
#[test]
fn bounded_terminal_jobs_retain_actual_progress() {
    let (mut s, rx) = queued();
    s.tools = Some(Toolchain {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    });
    for n in 0..105 {
        s.export(format!("{n}.mp4").into());
        let _ = rx.try_recv().unwrap();
        s.cancel_export();
    }
    assert_eq!(s.jobs.len(), 100);
    assert!(s.jobs.iter().all(|j| j.state == JobState::Cancelled));
    s.export("progress.mp4".into());
    let j = rx.try_recv().unwrap();
    let Work::Export { cancel, .. } = &j.work else {
        panic!()
    };
    let (tx, events) = mpsc::channel();
    reply(
        &s,
        &j,
        Done::Export {
            cancel: cancel.clone(),
            result: Ok(ExportHandle {
                cancel: cancel.clone(),
                events,
            }),
        },
    );
    tx.send(ExportEvent::Progress(0.42)).unwrap();
    s.poll();
    assert_eq!(s.export_progress, 0.42);
    assert_eq!(s.jobs.last().unwrap().progress, 0.42);
    tx.send(ExportEvent::Completed("progress.mp4".into()))
        .unwrap();
    s.poll();
    assert!(!s.exporting);
    assert_eq!(s.jobs.last().unwrap().state, JobState::Completed);
    assert_eq!(s.jobs.last().unwrap().progress, 1.0);
}

#[test]
fn subtitle_replies_require_current_revision_generation_and_unchanged_target() {
    for mode in 0..3 {
        let (mut s, rx) = queued();
        s.add_subtitle_track();
        let target = s.project.subtitle_tracks[0].clone();
        s.import_subtitles(
            "captions.srt".into(),
            subtitle_io::SubtitleFormat::Srt,
            target.id.clone(),
        );
        let j = rx.try_recv().unwrap();
        match mode {
            0 => s.edit(Edit::SetNotes {
                notes: "new revision".into(),
            }),
            1 => s.new_project(),
            _ => s.project.subtitle_tracks[0].name = "direct replacement".into(),
        }
        reply(
            &s,
            &j,
            Done::ImportSubtitles {
                target,
                result: Ok((
                    vec![timeline::SubtitleCue {
                        id: "worker-cue".into(),
                        start: Frame(0),
                        end: Frame(30),
                        text: "must not apply".into(),
                        style: Default::default(),
                    }],
                    vec![],
                )),
            },
        );
        s.poll();
        assert!(s.project.subtitle_tracks.iter().all(|t| t.cues.is_empty()));
    }
}
#[test]
fn subtitle_import_save_guards_and_single_undo() {
    let (mut s, rx) = queued();
    s.add_subtitle_track();
    let target = s.project.subtitle_tracks[0].clone();
    s.import_subtitles(
        "in.srt".into(),
        subtitle_io::SubtitleFormat::Srt,
        target.id.clone(),
    );
    let j = rx.try_recv().unwrap();
    s.save("new.json".into());
    assert!(!s.saving);
    assert!(rx.try_recv().is_err());
    reply(
        &s,
        &j,
        Done::ImportSubtitles {
            target: target.clone(),
            result: Ok((
                vec![
                    timeline::SubtitleCue {
                        id: "worker-id".into(),
                        start: Frame(0),
                        end: Frame(30),
                        text: "one".into(),
                        style: Default::default(),
                    },
                    timeline::SubtitleCue {
                        id: "worker-id-2".into(),
                        start: Frame(30),
                        end: Frame(60),
                        text: "two".into(),
                        style: Default::default(),
                    },
                ],
                vec![],
            )),
        },
    );
    s.poll();
    assert_eq!(s.project.subtitle_tracks[0].cues.len(), 2);
    let first = s.project.subtitle_tracks[0].cues[0].id.clone();
    s.undo();
    assert!(s.project.subtitle_tracks[0].cues.is_empty());
    s.add_subtitle(&target.id);
    assert_ne!(s.selected_subtitle().unwrap().1.id, first);
    s.save("new.json".into());
    let _ = rx.try_recv().unwrap();
    s.import_subtitles(
        "in.srt".into(),
        subtitle_io::SubtitleFormat::Srt,
        target.id.clone(),
    );
    s.export_subtitles(
        "out.srt".into(),
        subtitle_io::SubtitleFormat::Srt,
        target.id,
    );
    assert!(rx.try_recv().is_err());
}
#[test]
fn captured_sidecar_may_publish_after_final_check_races_edit_or_new() {
    use std::time::Duration;
    for new_document in [false, true] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(".agentteam")
            .join(format!(
                "studio-snapshot-race-{}-{new_document}",
                std::process::id()
            ));
        std::fs::create_dir_all(&root).unwrap();
        let (mut s, rx) = queued();
        s.base_dir = root.clone();
        s.add_subtitle_track();
        let track = s.project.subtitle_tracks[0].id.clone();
        s.add_subtitle(&track);
        let path = root.join("captured.srt");
        s.export_subtitles(path.clone(), subtitle_io::SubtitleFormat::Srt, track);
        let job = rx.try_recv().unwrap();
        let Work::ExportSubtitles {
            project,
            target,
            format,
            ..
        } = &job.work
        else {
            panic!("expected sidecar export")
        };
        let expected = subtitle_io::encode(target, project.profile.frame_rate, *format).unwrap();
        let project = project.clone();
        let target = target.clone();
        let format = *format;
        let epoch = s.generation.clone();
        let clock = s.revision_clock.clone();
        let generation = job.generation;
        let revision = job.revision;
        let destination = path.clone();
        let base = root.clone();
        let (checked_tx, checked_rx) = mpsc::sync_channel(0);
        let (resume_tx, resume_rx) = mpsc::sync_channel(0);
        let worker = thread::spawn(move || {
            let checks = AtomicU64::new(0);
            subtitle_files::write(&destination, &base, &project, None, &target, format, || {
                // Capture the final freshness answer, then deterministically pause
                // before returning it to the check/link branch. No sleeps or
                // production-only test hooks: the exact last atomic reads precede
                // the main thread's revision/generation invalidation.
                let obsolete = epoch.load(Ordering::Acquire) != generation
                    || clock.load(Ordering::Acquire) != revision;
                if checks.fetch_add(1, Ordering::Relaxed) == 1 {
                    assert!(!obsolete);
                    checked_tx.send(()).unwrap();
                    resume_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                }
                obsolete
            })
        });
        checked_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        if new_document {
            s.new_project();
        } else {
            let mut cue = s.selected_subtitle().unwrap().1.clone();
            cue.text = "later edited text must not leak into captured output".into();
            s.update_subtitle(cue);
        }
        let current = s.project.clone();
        let status = s.status.clone();
        resume_tx.send(()).unwrap();
        let published = worker.join().unwrap().unwrap();
        assert_eq!(std::fs::read(&published).unwrap(), expected);
        reply(&s, &job, Done::ExportSubtitles(Ok(published)));
        s.poll();
        assert_eq!(s.project, current);
        assert_eq!(
            s.status, status,
            "late obsolete reply must not replace current state"
        );
        assert!(s.document_path.is_none());
        assert_eq!(
            std::fs::read_dir(&root).unwrap().count(),
            1,
            "only coherent final sidecar remains"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn imported_cue_ids_never_reuse_a_reserved_identity() {
    let (mut s, rx) = queued();
    s.add_subtitle_track();
    let target = s.project.subtitle_tracks[0].clone();
    s.used_ids.insert("reserved-cue".into());
    s.import_subtitles(
        "in.srt".into(),
        subtitle_io::SubtitleFormat::Srt,
        target.id.clone(),
    );
    let j = rx.try_recv().unwrap();
    reply(
        &s,
        &j,
        Done::ImportSubtitles {
            target,
            result: Ok((
                vec![timeline::SubtitleCue {
                    id: "reserved-cue".into(),
                    start: Frame(0),
                    end: Frame(30),
                    text: "fresh identity".into(),
                    style: Default::default(),
                }],
                vec![],
            )),
        },
    );
    s.poll();
    assert_ne!(s.project.subtitle_tracks[0].cues[0].id, "reserved-cue");
}

#[test]
fn open_clears_extra_selection_and_advances_analysis_epoch() {
    let (mut s, rx) = queued();
    s.add_subtitle_track();
    let track = s.project.subtitle_tracks[0].id.clone();
    s.add_subtitle(&track);
    let epoch = s.analysis_epoch();
    s.open("opened.json".into());
    let j = rx.try_recv().unwrap();
    reply(
        &s,
        &j,
        Done::Open(Ok(Opened {
            project: Project::default(),
            base: ".".into(),
            path: "opened.json".into(),
            missing: vec![],
        })),
    );
    s.poll();
    assert!(s.extra_selection().is_none());
    assert_ne!(s.analysis_epoch(), epoch);
    assert!(!s.can_undo());
}

mod chapter_text;
mod chapters;
mod export_resolution;
mod missing_search;
mod relink;
mod seek;
mod selection;
