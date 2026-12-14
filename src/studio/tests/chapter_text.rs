use super::*;
use crate::chapter_io::ChapterFormat;
use std::{
    fs,
    time::{Duration, Instant},
};
const TEXT_GOLDEN: &str = "00:00 Intro caf\u{e9}\n00:10 A=B;C#D\n00:20 Fin \u{1f980}\\\n";
const OTHER_GOLDEN: &str = "00:00 Other intro\n00:10 Other middle\n00:20 Other final\n";
const LEGACY_GOLDEN: &str = ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/30\nSTART=0\nEND=300\ntitle=Intro\n[CHAPTER]\nTIMEBASE=1/30\nSTART=300\nEND=600\ntitle=Middle\n[CHAPTER]\nTIMEBASE=1/30\nSTART=600\nEND=1050\ntitle=Final\n";
// Never reuse or remove somebody else's fixtures, even after an interrupted run.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agentteam/chapter-text");
        fs::create_dir_all(&parent).unwrap();
        loop {
            let root = parent.join(format!(
                "task-b-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create owned scratch: {error}"),
            }
        }
    }
    fn inventory(&self) -> Vec<PathBuf> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into())
            .collect();
        names.sort();
        names
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text_project() -> Project {
    let mut project = Project::default();
    project.profile.frame_rate = Rate { num: 30, den: 1 };
    project.subtitle_tracks.push(timeline::SubtitleTrack {
        id: "duration-track".into(),
        name: "Duration".into(),
        hidden: true,
        locked: false,
        cues: vec![timeline::SubtitleCue {
            id: "duration-cue".into(),
            start: Frame(0),
            end: Frame(1050),
            text: "duration only".into(),
            style: Default::default(),
        }],
    });
    // Deliberately not chronological; the captured project must not be sorted in place.
    project.markers = vec![
        timeline::Marker {
            at: Frame(600),
            label: "Fin \u{1f980}\\".into(),
        },
        timeline::Marker {
            at: Frame(0),
            label: "Intro caf\u{e9}".into(),
        },
        timeline::Marker {
            at: Frame(300),
            label: "A=B;C#D".into(),
        },
    ];
    project
}
fn real_studio(root: &Path) -> Studio {
    let mut s = Studio::new(None, root.to_path_buf());
    s.project = text_project();
    s.saved_project = s.project.clone();
    s.document_path = Some(root.join("document.json"));
    s.edit(Edit::SetNotes {
        notes: "first edit".into(),
    });
    s.edit(Edit::SetNotes {
        notes: "second edit".into(),
    });
    s.undo();
    s.export_progress = 0.375;
    assert_eq!((s.undo.len(), s.redo.len()), (1, 1));
    s
}
type StudioInvariant = (
    Project,
    Project,
    Option<PathBuf>,
    PathBuf,
    bool,
    usize,
    usize,
    i64,
    (u64, u64),
    Vec<JobRecord>,
    f32,
);
fn invariant(s: &Studio) -> StudioInvariant {
    (
        s.project.clone(),
        s.saved_project.clone(),
        s.document_path.clone(),
        s.base_dir.clone(),
        s.dirty,
        s.undo.len(),
        s.redo.len(),
        s.playhead,
        s.gesture_stamp(),
        s.jobs.clone(),
        s.export_progress,
    )
}
fn no_video_job(s: &Studio) {
    assert!(s.tools.is_none());
    assert!(s.jobs.is_empty());
    assert!(!s.exporting);
    assert!(s.active_export.is_none());
    assert!(s.export_handle.is_none());
    assert!(s.export_cancel.is_none());
}
fn settle(s: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while s.chapters_exporting() {
        s.poll();
        assert!(
            Instant::now() < deadline,
            "chapter worker terminal timed out: {}",
            s.status
        );
        thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn format_capture_legacy_wrapper_and_new_text_work_are_immutable() {
    for format in [ChapterFormat::Ffmetadata, ChapterFormat::YoutubeText] {
        let (mut s, rx) = queued();
        s.project = text_project();
        s.project.notes = "captured non-marker data".into();
        s.document_path = Some("original.json".into());
        let expected = s.project.clone();
        let stamp = s.gesture_stamp();
        // Deliberately mismatched suffix: dispatch must use format, not filename.
        let path = PathBuf::from(" exact caf\u{e9}.ffmetadata");
        if format == ChapterFormat::Ffmetadata {
            s.export_chapters(path.clone());
        } else {
            s.export_chapters_as(path.clone(), format);
        }
        let job = rx.try_recv().unwrap();
        let (captured_path, base, project, document) = match (&job.work, format) {
            (
                Work::ExportChapters {
                    path,
                    base,
                    project,
                    document,
                },
                ChapterFormat::Ffmetadata,
            ) => (path, base, project, document),
            (
                Work::ExportChaptersAs {
                    path,
                    base,
                    project,
                    document,
                    format: captured,
                },
                ChapterFormat::YoutubeText,
            ) => {
                assert_eq!(*captured, ChapterFormat::YoutubeText);
                (path, base, project, document)
            }
            _ => panic!("legacy wrapper must keep old Work; text must use explicit-format Work"),
        };
        let pending = s.pending_chapters.as_ref().unwrap();
        assert_eq!(pending.format, format);
        assert_eq!((pending.ticket, pending.stamp), (job.ticket, stamp));
        assert_eq!((job.generation, job.revision), stamp);
        assert_eq!(&pending.project, &expected);
        assert_eq!(&pending.base, base);
        assert_eq!(&pending.document, document);
        assert_eq!(&pending.path, &path);
        assert_eq!(captured_path, &path);
        s.project.notes = "changed live project".into();
        s.base_dir = "changed-base".into();
        s.document_path = Some("changed.json".into());
        assert_eq!(project, &expected);
        assert_eq!(base, &PathBuf::from("."));
        assert_eq!(document, &Some(PathBuf::from("original.json")));
        assert_eq!(s.pending_chapters.as_ref().unwrap().project, expected);
        no_video_job(&s);
    }
}
#[test]
fn cross_format_aba_late_success_and_error_cannot_take_new_owner() {
    for (a_format, b_format) in [
        (ChapterFormat::Ffmetadata, ChapterFormat::YoutubeText),
        (ChapterFormat::YoutubeText, ChapterFormat::Ffmetadata),
    ] {
        for error in [false, true] {
            let (mut s, rx) = queued();
            let original = s.project.clone();
            s.export_chapters_as("A".into(), a_format);
            let a = rx.try_recv().unwrap();
            s.edit(Edit::SetNotes {
                notes: "intervening edit".into(),
            });
            assert!(!s.chapters_exporting());
            s.undo();
            assert_eq!(s.project, original, "equal-project ABA is intentional");
            s.export_chapters_as("B".into(), b_format);
            let b = rx.try_recv().unwrap();
            assert_ne!((a.ticket, a.revision), (b.ticket, b.revision));
            s.status = "B owns status".into();
            let before = invariant(&s);
            reply(
                &s,
                &a,
                Done::ExportChapters(if error {
                    Err("late A error".into())
                } else {
                    Ok("A".into())
                }),
            );
            s.poll();
            assert_eq!(s.pending_chapters.as_ref().unwrap().ticket, b.ticket);
            assert_eq!(s.pending_chapters.as_ref().unwrap().format, b_format);
            assert_eq!(s.status, "B owns status");
            assert_eq!(invariant(&s), before);
            reply(&s, &b, Done::ExportChapters(Ok("B".into())));
            s.poll();
            assert!(!s.chapters_exporting());
            assert!(s.status.starts_with("Exported marker chapters"));
            let status = s.status.clone();
            reply(&s, &a, Done::ExportChapters(Err("duplicate A".into())));
            reply(&s, &b, Done::ExportChapters(Err("duplicate B".into())));
            s.poll();
            assert_eq!(s.status, status);
            no_video_job(&s);
        }
    }
}
#[test]
fn text_own_stale_terminal_clears_pending_without_touching_state() {
    for field in 0..5 {
        for error in [false, true] {
            let (mut s, rx) = queued();
            s.export_chapters_as("captured".into(), ChapterFormat::YoutubeText);
            let job = rx.try_recv().unwrap();
            match field {
                0 => s.project.notes = "public project mutation".into(),
                1 => s.base_dir = "public-base".into(),
                2 => s.document_path = Some("public-document.json".into()),
                3 => {
                    s.revision += 1;
                    s.revision_clock.store(s.revision, Ordering::Release);
                }
                _ => {
                    s.generation.fetch_add(1, Ordering::AcqRel);
                }
            }
            s.status = "newer operation status".into();
            let before = invariant(&s);
            reply(
                &s,
                &job,
                Done::ExportChapters(if error {
                    Err("stale error".into())
                } else {
                    Ok("stale success".into())
                }),
            );
            s.poll();
            assert!(
                !s.chapters_exporting(),
                "own stale terminal releases field={field}, error={error}"
            );
            assert_eq!(s.status, "newer operation status");
            assert_eq!(invariant(&s), before);
            assert!(s.can_export_chapters());
            no_video_job(&s);
        }
    }
}
#[test]
fn text_envelope_before_take_and_same_stamp_save_document_freshness() {
    let (mut s, rx) = queued();
    s.export_chapters_as("captured".into(), ChapterFormat::YoutubeText);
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
        assert_eq!(s.pending_chapters.as_ref().unwrap().ticket, job.ticket);
        assert_eq!(s.status, status);
    }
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
    let before = invariant(&s);
    let status = s.status.clone();
    reply(
        &s,
        &job,
        Done::ExportChapters(Err("old document capture".into())),
    );
    s.poll();
    assert!(!s.chapters_exporting());
    assert_eq!(s.status, status);
    assert_eq!(invariant(&s), before);
    no_video_job(&s);
}
#[test]
fn text_route_honors_all_pending_guards_without_video_accounting() {
    let (mut s, rx) = queued();
    for guard in 0..6 {
        match guard {
            0 => s.saving = true,
            1 => s.exporting = true,
            2 => {
                s.pending_relink = Some(PendingRelink {
                    generation: 0,
                    revision: 0,
                    ticket: 0,
                    asset: AssetId::new("source").unwrap(),
                    original: asset(),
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
        let next_ticket = s.next_ticket;
        assert!(!s.can_export_chapters());
        s.export_chapters_as("blocked".into(), ChapterFormat::YoutubeText);
        assert!(!s.chapters_exporting(), "guard {guard}");
        assert!(rx.try_recv().is_err());
        assert_eq!(s.next_ticket, next_ticket);
        s.saving = false;
        s.exporting = false;
        s.pending_relink = None;
        s.pending_search = None;
        s.pending_imports.clear();
        s.pending_subtitles.clear();
        no_video_job(&s);
    }
    s.export_chapters_as("accepted".into(), ChapterFormat::YoutubeText);
    let accepted = rx.try_recv().unwrap();
    let next_ticket = s.next_ticket;
    s.export_chapters_as("duplicate".into(), ChapterFormat::YoutubeText);
    assert_eq!(s.next_ticket, next_ticket);
    assert_eq!(s.pending_chapters.as_ref().unwrap().ticket, accepted.ticket);
    assert!(rx.try_recv().is_err());
    reply(
        &s,
        &accepted,
        Done::ExportChapters(Err("retry terminal".into())),
    );
    s.poll();
    assert!(s.can_export_chapters());
    no_video_job(&s);
}
#[test]
fn text_full_and_disconnected_queue_leave_no_pending_and_allow_retry() {
    let (mut s, rx) = queued();
    for ticket in 0..IO_CAPACITY as u64 {
        assert!(s.enqueue(ticket, Work::Open("occupy".into())));
    }
    s.export_chapters_as("full".into(), ChapterFormat::YoutubeText);
    assert!(!s.chapters_exporting());
    assert!(s.status.contains("full or unavailable"));
    assert!(s.can_export_chapters());
    no_video_job(&s);
    for _ in 0..IO_CAPACITY {
        rx.try_recv().unwrap();
    }
    s.export_chapters_as("after-drain".into(), ChapterFormat::YoutubeText);
    let job = rx.try_recv().unwrap();
    assert!(matches!(
        &job.work,
        Work::ExportChaptersAs {
            format: ChapterFormat::YoutubeText,
            ..
        }
    ));
    reply(&s, &job, Done::ExportChapters(Err("done".into())));
    s.poll();
    drop(rx);
    s.export_chapters_as("disconnected".into(), ChapterFormat::YoutubeText);
    assert!(!s.chapters_exporting());
    assert!(s.can_export_chapters());
    assert!(s.status.contains("full or unavailable"));
    let (tx, rx) = mpsc::sync_channel(IO_CAPACITY);
    s.sender = Some(tx);
    s.export_chapters_as("after-reconnect".into(), ChapterFormat::YoutubeText);
    let retried = rx.try_recv().unwrap();
    assert!(s.chapters_exporting());
    reply(
        &s,
        &retried,
        Done::ExportChapters(Ok("after-reconnect".into())),
    );
    s.poll();
    assert!(!s.chapters_exporting());
    no_video_job(&s);
}
#[test]
fn real_text_worker_exact_literal_bytes_without_tools_or_history_changes() {
    let root = Scratch::new("exact");
    let mut s = real_studio(&root.0);
    let before = invariant(&s);
    let destination = root.0.join("chapters caf\u{e9}.ffmetadata");
    s.export_chapters_as(destination.clone(), ChapterFormat::YoutubeText);
    assert!(s.chapters_exporting());
    settle(&mut s);
    assert!(
        s.status.starts_with("Exported marker chapters"),
        "{}",
        s.status
    );
    assert_eq!(fs::read(&destination).unwrap(), TEXT_GOLDEN.as_bytes());
    assert_eq!(invariant(&s), before);
    assert_eq!(
        root.inventory(),
        vec![PathBuf::from("chapters caf\u{e9}.ffmetadata")]
    );
    no_video_job(&s);
}
#[test]
fn real_legacy_wrapper_keeps_ffmetadata_bytes_despite_txt_suffix() {
    let root = Scratch::new("legacy");
    let mut s = real_studio(&root.0);
    for marker in &mut s.project.markers {
        marker.label = match marker.at.0 {
            0 => "Intro",
            300 => "Middle",
            _ => "Final",
        }
        .into();
    }
    let before = invariant(&s);
    let destination = root.0.join("legacy.txt");
    s.export_chapters(destination.clone());
    settle(&mut s);
    assert!(
        s.status.starts_with("Exported marker chapters"),
        "{}",
        s.status
    );
    assert_eq!(fs::read(destination).unwrap(), LEGACY_GOLDEN.as_bytes());
    assert_eq!(invariant(&s), before);
    assert_eq!(root.inventory(), vec![PathBuf::from("legacy.txt")]);
    no_video_job(&s);
}
#[test]
fn real_text_worker_protects_existing_document_and_live_missing_media() {
    let root = Scratch::new("protection");
    let mut s = real_studio(&root.0);
    let live = root.0.join("live.mp4");
    let missing = root.0.join("missing.mp4");
    let document = root.0.join("document.json");
    let missing_document = root.0.join("missing-document.json");
    let existing = root.0.join("existing.txt");
    fs::write(&live, b"media sentinel").unwrap();
    fs::write(&document, b"document sentinel").unwrap();
    fs::write(&existing, b"existing sentinel").unwrap();
    for (id, name) in [("live", "live.mp4"), ("missing", "missing.mp4")] {
        let mut source = asset();
        source.path = name.into();
        s.project.assets.insert(AssetId::new(id).unwrap(), source);
    }
    let original_inventory = root.inventory();
    for target in [&existing, &document, &live, &missing, &missing_document] {
        s.document_path = Some(if target == &missing_document {
            missing_document.clone()
        } else {
            document.clone()
        });
        let before = invariant(&s);
        s.export_chapters_as(target.clone(), ChapterFormat::YoutubeText);
        assert!(s.chapters_exporting());
        settle(&mut s);
        assert!(
            s.status.starts_with("Error exporting marker chapters"),
            "{}",
            s.status
        );
        assert_eq!(invariant(&s), before);
        assert_eq!(fs::read(&existing).unwrap(), b"existing sentinel");
        assert_eq!(fs::read(&document).unwrap(), b"document sentinel");
        assert_eq!(fs::read(&live).unwrap(), b"media sentinel");
        assert!(!missing.exists());
        assert!(!missing_document.exists());
        assert_eq!(
            root.inventory(),
            original_inventory,
            "no private staging leftovers"
        );
        no_video_job(&s);
    }
    let fresh = root.0.join("fresh.txt");
    let before = invariant(&s);
    s.export_chapters_as(fresh.clone(), ChapterFormat::YoutubeText);
    settle(&mut s);
    assert!(
        s.status.starts_with("Exported marker chapters"),
        "{}",
        s.status
    );
    assert_eq!(fs::read(fresh).unwrap(), TEXT_GOLDEN.as_bytes());
    assert_eq!(invariant(&s), before);
    assert_eq!(root.inventory().len(), original_inventory.len() + 1);
    no_video_job(&s);
}
#[test]
fn real_text_worker_rejects_invalid_text_before_creating_files() {
    let root = Scratch::new("invalid");
    let mut s = real_studio(&root.0);
    s.project.markers.retain(|marker| marker.at != Frame(600));
    // Valid legacy project, invalid text marker count: catches a legacy-only stub.
    let before = invariant(&s);
    let destination = root.0.join("invalid.txt");
    s.export_chapters_as(destination.clone(), ChapterFormat::YoutubeText);
    settle(&mut s);
    assert!(
        s.status.starts_with("Error exporting marker chapters"),
        "{}",
        s.status
    );
    assert!(!destination.exists());
    assert!(
        root.inventory().is_empty(),
        "encoder failure must precede staging"
    );
    assert_eq!(invariant(&s), before);
    no_video_job(&s);
}
#[test]
fn two_workers_one_winner_has_one_complete_captured_text_and_no_stages() {
    let root = Scratch::new("two-workers");
    let destination = root.0.join("winner.txt");
    // Independent Studios provide independent serial I/O workers.
    let mut a = real_studio(&root.0);
    let mut b = real_studio(&root.0);
    for marker in &mut b.project.markers {
        marker.label = match marker.at.0 {
            0 => "Other intro",
            300 => "Other middle",
            _ => "Other final",
        }
        .into();
    }
    let before_a = invariant(&a);
    let before_b = invariant(&b);
    a.export_chapters_as(destination.clone(), ChapterFormat::YoutubeText);
    b.export_chapters_as(destination.clone(), ChapterFormat::YoutubeText);
    assert!(a.chapters_exporting() && b.chapters_exporting());
    let deadline = Instant::now() + Duration::from_secs(5);
    while a.chapters_exporting() || b.chapters_exporting() {
        a.poll();
        b.poll();
        assert!(Instant::now() < deadline, "two worker terminals timed out");
        thread::sleep(Duration::from_millis(2));
    }
    let a_won = a.status.starts_with("Exported marker chapters");
    let b_won = b.status.starts_with("Exported marker chapters");
    assert_ne!(
        a_won, b_won,
        "exactly one NEW-only publication wins: A={}, B={}",
        a.status, b.status
    );
    let loser = if a_won { &b } else { &a };
    assert!(
        loser.status.starts_with("Error exporting marker chapters"),
        "{}",
        loser.status
    );
    assert_eq!(
        fs::read(destination).unwrap(),
        if a_won {
            TEXT_GOLDEN.as_bytes()
        } else {
            OTHER_GOLDEN.as_bytes()
        }
    );
    assert_eq!(root.inventory(), vec![PathBuf::from("winner.txt")]);
    assert_eq!(invariant(&a), before_a);
    assert_eq!(invariant(&b), before_b);
    no_video_job(&a);
    no_video_job(&b);
}
