use super::*;

#[test]
fn chapter_admission_queue_retry() {
    let (mut s, rx) = queued();
    assert!(
        s.can_export_chapters(),
        "chapters need no tools or codec prevalidation"
    );
    assert!(!s.chapters_exporting());
    let ticket = s.next_ticket;
    for guard in 0..6 {
        let original = asset();
        match guard {
            0 => s.saving = true,
            1 => s.exporting = true,
            2 => {
                s.pending_relink = Some(PendingRelink {
                    generation: 0,
                    revision: 0,
                    ticket: 0,
                    asset: AssetId::new("source").unwrap(),
                    original,
                    base: s.base_dir.clone(),
                    cancel: CancelToken::default(),
                })
            }
            3 => {
                s.pending_search = Some(PendingSearch {
                    generation: 0,
                    revision: 0,
                    ticket: 0,
                    project: s.project.clone(),
                    base: s.base_dir.clone(),
                    cancel: CancelToken::default(),
                })
            }
            4 => {
                s.pending_imports.insert("pending.mp4".into());
            }
            _ => {
                s.pending_subtitles.insert(123);
            }
        }
        assert!(!s.can_export_chapters(), "guard {guard}");
        s.export_chapters("rejected.ffmetadata".into());
        assert!(!s.chapters_exporting());
        assert!(rx.try_recv().is_err());
        assert_eq!(s.next_ticket, ticket);
        s.saving = false;
        s.exporting = false;
        s.pending_relink = None;
        s.pending_search = None;
        s.pending_imports.clear();
        s.pending_subtitles.clear();
    }
    s.export_chapters("chapters.ffmetadata".into());
    let job = rx
        .try_recv()
        .expect("accepted chapter request must enqueue");
    assert!(matches!(job.work, Work::ExportChapters { .. }));
    assert!(s.chapters_exporting());
    assert!(!s.can_export_chapters());
    s.export_chapters("duplicate.ffmetadata".into());
    assert!(rx.try_recv().is_err());
    reply(&s, &job, Done::ExportChapters(Err("retry".into())));
    s.poll();
    assert!(!s.chapters_exporting());
    assert!(s.status.contains("retry"));
    s.export_chapters("retried.ffmetadata".into());
    assert!(rx.try_recv().is_ok());
    assert!(s.jobs.is_empty());
    assert!(s.active_export.is_none());
    assert!(s.export_cancel.is_none());
}

#[test]
fn chapter_full_disconnected_and_import_reply_retry() {
    let (mut s, rx) = queued();
    for ticket in 0..IO_CAPACITY as u64 {
        assert!(s.enqueue(ticket, Work::Open("occupy".into())));
    }
    s.export_chapters("full".into());
    assert!(!s.chapters_exporting());
    assert!(s.jobs.is_empty());
    assert!(!s.exporting);
    for _ in 0..IO_CAPACITY {
        rx.try_recv().unwrap();
    }
    s.export_chapters("after-drain".into());
    let job = rx.try_recv().unwrap();
    reply(&s, &job, Done::ExportChapters(Err("done".into())));
    s.poll();
    drop(rx);
    s.export_chapters("disconnected".into());
    assert!(!s.chapters_exporting());
    let (tx, rx) = mpsc::sync_channel(IO_CAPACITY);
    s.sender = Some(tx);
    s.import("pending.mp4".into());
    let import = rx.try_recv().unwrap();
    s.export_chapters("blocked-import".into());
    assert!(!s.chapters_exporting());
    let Work::Import { key, .. } = &import.work else {
        panic!("import")
    };
    reply(
        &s,
        &import,
        Done::Import {
            key: key.clone(),
            result: Err("probe".into()),
        },
    );
    s.poll();
    s.add_subtitle_track();
    let target = s.project.subtitle_tracks[0].clone();
    s.import_subtitles(
        "pending.srt".into(),
        subtitle_io::SubtitleFormat::Srt,
        target.id.clone(),
    );
    let subtitles = rx.try_recv().unwrap();
    s.export_chapters("blocked-subtitles".into());
    assert!(!s.chapters_exporting());
    reply(
        &s,
        &subtitles,
        Done::ImportSubtitles {
            target,
            result: Err("parse".into()),
        },
    );
    s.poll();
    s.export_chapters("retry".into());
    assert!(s.chapters_exporting());
    assert!(rx.try_recv().is_ok());
    assert!(s.jobs.is_empty());
}

#[test]
fn chapter_enqueue_captures_full_snapshot() {
    let (mut s, rx) = queued();
    s.document_path = Some("original.json".into());
    s.project.notes = "non-marker project data".into();
    s.project.markers.push(timeline::Marker {
        at: Frame(5),
        label: "原文".into(),
    });
    let expected = s.project.clone();
    let stamp = s.gesture_stamp();
    s.export_chapters(" exact 路径.ffmetadata ".into());
    let job = rx.try_recv().unwrap();
    let Work::ExportChapters {
        path,
        base,
        project,
        document,
    } = &job.work
    else {
        panic!("chapters")
    };
    assert_eq!(project, &expected);
    assert_eq!(path, &PathBuf::from(" exact 路径.ffmetadata "));
    assert_eq!(base, &s.base_dir);
    assert_eq!(document, &s.document_path);
    let pending = s.pending_chapters.as_ref().unwrap();
    assert_eq!(pending.ticket, job.ticket);
    assert_eq!(pending.stamp, stamp);
    assert_eq!(&pending.path, path);
    s.project.notes = "direct mutation".into();
    s.base_dir = "different".into();
    s.document_path = Some("different.json".into());
    assert_eq!(project, &expected);
    assert_eq!(base, &PathBuf::from("."));
    assert_eq!(document, &Some(PathBuf::from("original.json")));
}

#[test]
fn chapter_ticket_aba_and_skip() {
    let (mut s, rx) = queued();
    let original = s.project.clone();
    s.export_chapters("A".into());
    let a = rx.try_recv().unwrap();
    s.edit(Edit::SetNotes {
        notes: "changed".into(),
    });
    assert!(!s.chapters_exporting());
    s.undo();
    assert_eq!(s.project, original);
    s.export_chapters("B".into());
    let b = rx.try_recv().unwrap();
    s.status = "B owns status".into();
    reply(&s, &a, Done::ExportChapters(Ok("A".into())));
    s.poll();
    assert_eq!(s.pending_chapters.as_ref().unwrap().ticket, b.ticket);
    assert_eq!(s.status, "B owns status");
    reply(&s, &b, Done::ExportChapters(Ok("B".into())));
    s.poll();
    assert!(!s.chapters_exporting());
    let status = s.status.clone();
    reply(&s, &a, Done::ExportChapters(Err("old A".into())));
    reply(&s, &b, Done::ExportChapters(Err("duplicate B".into())));
    s.poll();
    assert_eq!(s.status, status);
    for operation in 0..4 {
        s.export_chapters("skip".into());
        let _skipped = rx.try_recv().unwrap();
        match operation {
            0 => s.new_project(),
            1 => {
                s.open("open.json".into());
                rx.try_recv().unwrap();
            }
            2 => s.set_base_dir("new-base".into()),
            _ => s.invalidate_generation(),
        }
        assert!(
            !s.chapters_exporting(),
            "generation invalidation requires no reply"
        );
    }
    s.export_chapters("before-redo".into());
    rx.try_recv().unwrap();
    s.edit(Edit::SetNotes {
        notes: "redo me".into(),
    });
    s.undo();
    s.export_chapters("invalidate-redo".into());
    rx.try_recv().unwrap();
    s.redo();
    assert!(!s.chapters_exporting());
}

#[test]
fn chapter_matching_stale_success_and_error_are_silent() {
    for field in 0..4 {
        for error in [false, true] {
            let (mut s, rx) = queued();
            s.export_chapters("captured".into());
            let job = rx.try_recv().unwrap();
            match field {
                0 => s.project.notes = "public project mutation".into(),
                1 => s.base_dir = "public-base".into(),
                2 => s.document_path = Some("public-document.json".into()),
                _ => {
                    s.revision += 1;
                    s.revision_clock.store(s.revision, Ordering::Release);
                }
            }
            s.status = "keep this newer status".into();
            let before = s.project.clone();
            let base = s.base_dir.clone();
            let document = s.document_path.clone();
            let done = if error {
                Err("stale error".into())
            } else {
                Ok("stale success".into())
            };
            reply(&s, &job, Done::ExportChapters(done));
            s.poll();
            assert!(
                !s.chapters_exporting(),
                "own stale terminal clears: field={field} error={error}"
            );
            assert_eq!(s.status, "keep this newer status");
            assert_eq!(s.project, before);
            assert_eq!(s.base_dir, base);
            assert_eq!(s.document_path, document);
        }
    }
}

#[test]
fn chapter_envelope_identity_precedes_take_and_save_document_freshness() {
    let (mut s, rx) = queued();
    s.export_chapters("captured".into());
    let job = rx.try_recv().unwrap();
    for (generation, revision, ticket) in [
        (job.generation + 1, job.revision, job.ticket),
        (job.generation, job.revision + 1, job.ticket),
        (job.generation, job.revision, job.ticket + 1),
    ] {
        s.reply_sender
            .send(Reply {
                generation,
                revision,
                ticket,
                done: Done::ExportChapters(Err("wrong envelope".into())),
            })
            .unwrap();
        let status = s.status.clone();
        s.poll();
        assert!(s.chapters_exporting());
        assert_eq!(s.status, status);
    }
    // Asymmetric admission: a later same-base save remains allowed.
    let stamp = s.gesture_stamp();
    s.save("new-document.json".into());
    let save = rx.try_recv().unwrap();
    reply(
        &s,
        &save,
        Done::Save(Ok(Saved {
            project: s.project.clone(),
            missing: vec![],
            base: s.base_dir.clone(),
            path: "new-document.json".into(),
        })),
    );
    s.poll();
    assert_eq!(s.gesture_stamp(), stamp);
    let status = s.status.clone();
    reply(&s, &job, Done::ExportChapters(Err("old document".into())));
    s.poll();
    assert!(!s.chapters_exporting());
    assert_eq!(s.status, status);
    assert_eq!(s.document_path, Some("new-document.json".into()));
}

#[test]
fn marker_history_and_snapshot_invariance() {
    let (mut s, rx) = queued();
    let first = timeline::Marker {
        at: Frame(7),
        label: "first".into(),
    };
    s.edit(Edit::AddMarker {
        marker: first.clone(),
    });
    assert_eq!(s.undo.len(), 1);
    s.edit(Edit::UpdateMarker {
        index: 0,
        replacement: timeline::Marker {
            label: "second".into(),
            ..first.clone()
        },
    });
    assert_eq!(s.undo.len(), 2);
    s.edit(Edit::RemoveMarker { index: 0 });
    assert_eq!(s.undo.len(), 3);
    s.undo();
    let revision = s.revision;
    let replacement = s.project.markers[0].clone();
    s.edit(Edit::UpdateMarker {
        index: 0,
        replacement,
    });
    s.edit(Edit::UpdateMarker {
        index: 99,
        replacement: first,
    });
    assert_eq!(s.undo.len(), 2);
    assert_eq!(s.redo.len(), 1);
    assert_eq!(s.revision, revision);
    s.seek(0);
    for error in [false, true] {
        let before = (
            s.project.clone(),
            s.saved_project.clone(),
            s.document_path.clone(),
            s.base_dir.clone(),
            s.dirty,
            s.undo.len(),
            s.redo.len(),
            s.playhead,
            s.gesture_stamp(),
        );
        s.export_chapters("history".into());
        let job = rx.try_recv().unwrap();
        reply(
            &s,
            &job,
            Done::ExportChapters(if error {
                Err("failure".into())
            } else {
                Ok("history".into())
            }),
        );
        s.poll();
        assert_eq!(
            (
                s.project.clone(),
                s.saved_project.clone(),
                s.document_path.clone(),
                s.base_dir.clone(),
                s.dirty,
                s.undo.len(),
                s.redo.len(),
                s.playhead,
                s.gesture_stamp()
            ),
            before
        );
    }
}

fn publication_root(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".agentteam/markers")
        .join(format!("controller-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    root
}
fn chapter_project() -> Project {
    let mut p = Project::default();
    p.subtitle_tracks.push(timeline::SubtitleTrack {
        id: "subtitles".into(),
        name: "Subtitles".into(),
        hidden: false,
        locked: false,
        cues: vec![timeline::SubtitleCue {
            id: "cue".into(),
            start: Frame(0),
            end: Frame(30),
            text: "duration".into(),
            style: Default::default(),
        }],
    });
    p.markers.push(timeline::Marker {
        at: Frame(0),
        label: "Unicode 章节 = ; #".into(),
    });
    p
}

#[test]
fn protected_byte_publication() {
    use std::fs;
    let root = publication_root("protected");
    let mut p = chapter_project();
    let expected = crate::chapter_io::encode(&p).unwrap();
    let path = root.join("章节.ffmetadata");
    chapter_files::write(&path, &root, &p, None, || false).unwrap();
    assert_eq!(fs::read(&path).unwrap(), expected);
    for (i, missing) in [false, true].into_iter().enumerate() {
        let source = root.join(format!("source-{i}.mp4"));
        let document = root.join(format!("document-{i}.json"));
        if !missing {
            fs::write(&source, b"media sentinel").unwrap();
            fs::write(&document, b"document sentinel").unwrap();
        }
        let mut a = asset();
        a.path = source.file_name().unwrap().into();
        p.assets
            .insert(AssetId::new(format!("source-{i}")).unwrap(), a);
        for protected in [&source, &document] {
            assert!(
                subtitle_files::write_bytes(
                    protected,
                    &root,
                    &p,
                    Some(&document),
                    b"overwrite",
                    || false
                )
                .is_err()
            );
            if missing {
                assert!(!protected.exists());
            }
        }
        if !missing {
            assert_eq!(fs::read(source).unwrap(), b"media sentinel");
            assert_eq!(fs::read(document).unwrap(), b"document sentinel");
        }
    }
    assert!(subtitle_files::write_bytes(&path, &root, &p, None, b"overwrite", || false).is_err());
    assert_eq!(fs::read(&path).unwrap(), expected);
    let directory = root.join("directory");
    fs::create_dir(&directory).unwrap();
    assert!(subtitle_files::write_bytes(&directory, &root, &p, None, b"no", || false).is_err());
    let alias = root.join("alias.ffmetadata");
    fs::hard_link(&path, &alias).unwrap();
    assert!(subtitle_files::write_bytes(&alias, &root, &p, None, b"no", || false).is_err());
    for name in ["https://example.invalid/out", "output:stream"] {
        assert!(
            subtitle_files::write_bytes(Path::new(name), &root, &p, None, b"no", || false).is_err()
        );
    }
    #[cfg(windows)]
    for name in ["NUL", "CON.ffmetadata", "bad. "] {
        assert!(
            subtitle_files::write_bytes(&root.join(name), &root, &p, None, b"no", || false)
                .is_err()
        );
    }
    assert!(!fs::read_dir(&root).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".shotcut-subtitle-")
    }));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn publication_cleanup_cap_and_complete_no_replace_winner() {
    use std::{fs, sync::Barrier};
    let root = publication_root("race");
    let p = chapter_project();
    let destination = root.join("winner.ffmetadata");
    let calls = AtomicU64::new(0);
    assert!(
        subtitle_files::write_bytes(&destination, &root, &p, None, b"stale", || calls
            .fetch_add(1, Ordering::Relaxed)
            > 0)
        .unwrap_err()
        .contains("obsolete")
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    assert!(
        subtitle_files::write_bytes(
            &destination,
            &root,
            &p,
            None,
            &vec![0; 4 * 1024 * 1024 + 1],
            || false
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    let mut invalid = p.clone();
    invalid.markers.clear();
    assert!(chapter_files::write(&destination, &root, &invalid, None, || false).is_err());
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        0,
        "encoder failure precedes staging"
    );
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (*b"ab")
        .into_iter()
        .map(|byte| {
            let (root, p, destination, barrier) = (
                root.clone(),
                p.clone(),
                destination.clone(),
                barrier.clone(),
            );
            thread::spawn(move || {
                let bytes = vec![byte; 8192];
                barrier.wait();
                subtitle_files::write_bytes(&destination, &root, &p, None, &bytes, || false)
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let bytes = fs::read(destination).unwrap();
    assert!(bytes == vec![b'a'; 8192] || bytes == vec![b'b'; 8192]);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn protected_staging_like_missing_media_document_and_directory_alias() {
    use std::fs;
    let root = publication_root("protected-stages");
    let mut p = chapter_project();
    // Cover the publisher's exact private directory/sidecar spelling, not a
    // new staging scheme. Every missing protected descendant must stay absent.
    let protected: Vec<_> = (0..64)
        .map(|counter| {
            root.join(format!(
                ".shotcut-subtitle-{}-{counter}",
                std::process::id()
            ))
        })
        .collect();
    for (i, directory) in protected.iter().enumerate() {
        let mut a = asset();
        a.path = directory.file_name().unwrap().into();
        a.path.push("sidecar");
        p.assets
            .insert(AssetId::new(format!("protected-{i}")).unwrap(), a);
    }
    let document = root.join(format!(
        ".shotcut-subtitle-{}-64/sidecar",
        std::process::id()
    ));
    let destination = root.join("out.ffmetadata");
    chapter_files::write(&destination, &root, &p, Some(&document), || false).unwrap();
    assert_eq!(
        fs::read(&destination).unwrap(),
        crate::chapter_io::encode(&p).unwrap()
    );
    for directory in protected {
        assert!(
            !directory.exists(),
            "protected missing stage-like media stays missing"
        );
    }
    assert!(!document.exists());
    assert!(!document.parent().unwrap().exists());
    #[cfg(windows)]
    {
        let media = root.join("media");
        fs::create_dir(&media).unwrap();
        let alias = root.join("alias");
        std::os::windows::fs::symlink_dir(&media, &alias).unwrap();
        let mut a = asset();
        a.path = "media/missing.mp4".into();
        p.assets.insert(AssetId::new("aliased-source").unwrap(), a);
        assert!(
            subtitle_files::write_bytes(&alias.join("MISSING.MP4"), &root, &p, None, b"no", || {
                false
            })
            .is_err()
        );
        assert!(!media.join("missing.mp4").exists());
        fs::remove_dir(alias).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}
