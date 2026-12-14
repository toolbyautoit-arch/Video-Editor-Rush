use shotcut::{
    studio::{ExtraSelection, Selection, Studio},
    subtitle_io::SubtitleFormat,
    timeline::{Asset, AssetId, Edit, Frame, Rate, VideoInfo},
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn studio() -> Studio {
    Studio::new(None, ".".into())
}
fn captions(s: &mut Studio) -> String {
    s.add_subtitle_track();
    s.project.subtitle_tracks.last().unwrap().id.clone()
}
fn fixture() -> Studio {
    let mut s = studio();
    let id = AssetId::new("fixture").unwrap();
    s.project.assets.insert(
        id.clone(),
        Asset {
            path: "clip.mp4".into(),
            duration: Frame(90),
            duration_rate: Rate::new(30, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 160,
                height: 90,
                frame_rate: Rate::new(30, 1).unwrap(),
                time_base: Rate::new(1, 30).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    s.append(id.clone());
    s.append(id);
    let c = s.project.tracks[0].clips[0].id.clone();
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: c,
    }));
    s
}
#[test]
fn populated_subtitle_document_cannot_change_base() {
    let mut s = studio();
    let track = captions(&mut s);
    s.add_subtitle(&track);
    s.set_base_dir("different-base".into());
    assert_eq!(s.base_dir, PathBuf::from("."));
    assert!(s.status.starts_with("Error:"));
}
#[test]
fn subtitle_selection_history_clamp_and_nonreuse() {
    let mut s = studio();
    let track = captions(&mut s);
    s.add_subtitle(&track);
    let cue = s.selected_subtitle().unwrap().1.clone();
    assert_eq!(cue.end, Frame(90));
    assert_eq!(cue.text, "Subtitle");
    assert!(s.selected.is_none());
    let mut replacement = cue.clone();
    replacement.text = "changed\r\ncaption".into();
    s.update_subtitle(replacement);
    assert_eq!(s.selected_subtitle().unwrap().1.text, "changed\ncaption");
    s.undo();
    assert_eq!(s.selected_subtitle().unwrap().1.text, "Subtitle");
    s.redo();
    assert_eq!(s.selected_subtitle().unwrap().1.text, "changed\ncaption");
    s.edit(Edit::RemoveSubtitle {
        cue: cue.id.clone(),
    });
    assert!(s.extra_selection().is_none());
    s.undo();
    assert_eq!(
        s.extra_selection(),
        Some(&ExtraSelection::Subtitle {
            track: track.clone(),
            cue: cue.id.clone()
        })
    );
    s.undo();
    s.undo();
    s.add_subtitle(&track);
    assert_ne!(s.selected_subtitle().unwrap().1.id, cue.id);
    s.select(None);
    assert!(s.extra_selection().is_none());
    s.select_subtitle(&track, "missing");
    assert!(s.extra_selection().is_none());
}
#[test]
fn crossfade_changes_are_single_undoable_edits_and_selection_is_exclusive() {
    let mut s = fixture();
    let cut = s.project.clone();
    s.add_crossfade(Frame(12));
    assert!(s.selected.is_none());
    let id = s.selected_transition().unwrap().id.clone();
    assert_eq!(s.project.tracks[0].clips[1].start, Frame(78));
    s.set_crossfade_duration(Frame(15));
    assert_eq!(s.selected_transition().unwrap().duration, Frame(15));
    s.undo();
    assert_eq!(s.selected_transition().unwrap().duration, Frame(12));
    s.remove_crossfade();
    assert!(s.extra_selection().is_none());
    assert_eq!(s.project, cut);
    s.undo();
    assert_eq!(s.selected_transition().unwrap().id, id);
    let media = s.project.tracks[0].clips[0].id.clone();
    s.select(Some(Selection {
        track: "track-1".into(),
        clip: media,
    }));
    assert!(s.extra_selection().is_none());
    s.select_transition(&id);
    assert!(s.selected_clip().is_none());
    let epoch = s.analysis_epoch();
    s.new_project();
    assert!(s.extra_selection().is_none());
    assert_ne!(epoch, s.analysis_epoch());
    assert!(!s.can_undo());
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        Self::at_timestamp(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        )
    }

    fn at_timestamp(timestamp: u128) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agentteam");
        std::fs::create_dir_all(&parent).unwrap();
        loop {
            // Wall-clock ticks may repeat on parallel Windows test threads.
            // Only own a directory after exclusive creation; never adopt one
            // that another fixture (or an earlier process) can still clean up.
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let p = parent.join(format!(
                "studio-extras-{}-{timestamp}-{sequence}",
                std::process::id()
            ));
            match std::fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create scratch directory {}: {error}", p.display()),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn scratch_same_clock_tick_cannot_delete_another_tests_export() {
    // Windows wall-clock readings can repeat across parallel test threads.
    // Two equal readings must still allocate independently owned directories.
    let timestamp = 1;
    let exporter = Scratch::at_timestamp(timestamp);
    let other_test = Scratch::at_timestamp(timestamp);
    let destination = exporter.0.join("out.srt");
    std::fs::write(&destination, b"published subtitle sentinel").unwrap();
    drop(other_test);
    assert_eq!(
        std::fs::read(&destination).expect("another test's Drop deleted the export directory"),
        b"published subtitle sentinel"
    );
}

fn settle(s: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        s.poll();
        if !s.status.starts_with("Importing subtitles")
            && !s.status.starts_with("Exporting subtitles")
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("worker did not finish: {}", s.status);
}
#[test]
fn subtitle_import_is_one_undo_and_export_is_fresh_only() {
    let dir = Scratch::new();
    let input = dir.0.join("in.srt");
    std::fs::write(
        &input,
        "1\n00:00:00,000 --> 00:00:01,000\nfirst\n\n2\n00:00:01,000 --> 00:00:02,000\nsecond\n",
    )
    .unwrap();
    let mut s = Studio::new(None, dir.0.clone());
    let track = captions(&mut s);
    s.import_subtitles(input, SubtitleFormat::Srt, track.clone());
    settle(&mut s);
    assert_eq!(s.project.subtitle_tracks[0].cues.len(), 2, "{}", s.status);
    s.undo();
    assert!(s.project.subtitle_tracks[0].cues.is_empty());
    s.redo();
    let out = dir.0.join("out.srt");
    s.export_subtitles(out.clone(), SubtitleFormat::Srt, track.clone());
    settle(&mut s);
    let bytes = std::fs::read(&out).unwrap();
    s.export_subtitles(out.clone(), SubtitleFormat::Srt, track);
    settle(&mut s);
    assert!(s.status.starts_with("Error"));
    assert_eq!(std::fs::read(out).unwrap(), bytes);
}
#[test]
fn rejected_subtitle_export_preserves_existing_file_and_hard_link() {
    let dir = Scratch::new();
    let out = dir.0.join("existing.srt");
    let alias = dir.0.join("existing-alias.srt");
    let sentinel = b"existing subtitle sentinel\0\xff";
    std::fs::write(&out, sentinel).unwrap();
    std::fs::hard_link(&out, &alias).unwrap();
    let mut s = Studio::new(None, dir.0.clone());
    let track = captions(&mut s);
    s.add_subtitle(&track);
    let before = s.project.clone();
    for destination in [&out, &alias] {
        s.export_subtitles(destination.clone(), SubtitleFormat::Srt, track.clone());
        settle(&mut s);
        assert!(s.status.starts_with("Error"), "{}", s.status);
        assert_eq!(std::fs::read(&out).unwrap(), sentinel);
        assert_eq!(std::fs::read(&alias).unwrap(), sentinel);
        assert_eq!(s.project, before);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 2);
    }
}

#[cfg(any(unix, windows))]
#[test]
fn rejected_subtitle_export_preserves_existing_and_dangling_symlinks() {
    let dir = Scratch::new();
    let out = dir.0.join("existing.srt");
    let alias = dir.0.join("alias.srt");
    let missing = dir.0.join("missing.srt");
    let dangling = dir.0.join("dangling.srt");
    let sentinel = b"existing subtitle sentinel\0\xff";
    std::fs::write(&out, sentinel).unwrap();
    #[cfg(windows)]
    let symlink = std::os::windows::fs::symlink_file;
    #[cfg(unix)]
    let symlink = std::os::unix::fs::symlink;
    symlink(&out, &alias).expect("create existing-file symlink");
    symlink(&missing, &dangling).expect("create dangling symlink");
    let mut s = Studio::new(None, dir.0.clone());
    let track = captions(&mut s);
    s.add_subtitle(&track);
    for (destination, target) in [(&alias, &out), (&dangling, &missing)] {
        s.export_subtitles(destination.clone(), SubtitleFormat::Srt, track.clone());
        settle(&mut s);
        assert!(s.status.starts_with("Error"), "{}", s.status);
        assert_eq!(std::fs::read_link(destination).unwrap(), *target);
        assert_eq!(std::fs::read(&out).unwrap(), sentinel);
        assert!(!missing.exists());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 3);
    }
    // Remove the links explicitly so recursive Windows cleanup cannot follow them.
    std::fs::remove_file(alias).unwrap();
    std::fs::remove_file(dangling).unwrap();
}

#[test]
fn invalid_or_oversized_import_does_not_mutate_project() {
    let dir = Scratch::new();
    let mut s = Studio::new(None, dir.0.clone());
    let track = captions(&mut s);
    let before = s.project.clone();
    for (name, bytes) in [
        ("invalid.srt", vec![255]),
        ("large.srt", vec![b'x'; 4 * 1024 * 1024 + 1]),
    ] {
        let p = dir.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        s.import_subtitles(p, SubtitleFormat::Srt, track.clone());
        settle(&mut s);
        assert!(s.status.starts_with("Error"), "{}", s.status);
        assert_eq!(s.project, before);
    }
}
#[test]
fn export_cannot_create_missing_media_or_document_paths() {
    let dir = Scratch::new();
    let mut s = fixture();
    s.base_dir = dir.0.clone();
    let track = captions(&mut s);
    s.add_subtitle(&track);
    for target in ["clip.mp4", "project.json"] {
        s.document_path = Some(dir.0.join("project.json"));
        let path = dir.0.join(target);
        s.export_subtitles(path.clone(), SubtitleFormat::Srt, track.clone());
        settle(&mut s);
        assert!(s.status.starts_with("Error"), "{}", s.status);
        assert!(!path.exists());
    }
}
#[test]
fn update_cannot_change_selected_cue_identity() {
    let mut s = studio();
    let track = captions(&mut s);
    s.add_subtitle(&track);
    let before = s.project.clone();
    let mut cue = s.selected_subtitle().unwrap().1.clone();
    cue.id = "replacement".into();
    s.update_subtitle(cue);
    assert_eq!(s.project, before);
    assert!(s.status.starts_with("Error"));
}

#[test]
fn caption_locks_and_invalid_transition_leave_history_and_project_unchanged() {
    let mut s = fixture();
    let before = s.project.clone();
    s.add_crossfade(Frame(1));
    assert_eq!(s.project, before);
    let track = captions(&mut s);
    s.add_subtitle(&track);
    s.edit(Edit::SetSubtitleTrackFlags {
        track: track.clone(),
        hidden: false,
        locked: true,
    });
    let before = s.project.clone();
    let mut cue = s.selected_subtitle().unwrap().1.clone();
    cue.text = "locked update".into();
    s.update_subtitle(cue);
    assert_eq!(s.project, before);
    assert!(s.status.starts_with("Error"));
    s.add_subtitle(&track);
    assert_eq!(s.project, before);
}

#[test]
fn input_directories_and_protocols_are_rejected_without_project_mutation() {
    let dir = Scratch::new();
    let mut s = Studio::new(None, dir.0.clone());
    let track = captions(&mut s);
    let before = s.project.clone();
    for path in [
        dir.0.clone(),
        PathBuf::from("https://example.test/captions.srt"),
    ] {
        s.import_subtitles(path, SubtitleFormat::Srt, track.clone());
        settle(&mut s);
        assert!(s.status.starts_with("Error"), "{}", s.status);
        assert_eq!(s.project, before);
    }
}

#[cfg(windows)]
#[test]
fn sidecar_rejects_media_alias_through_directory_symlink() {
    let dir = Scratch::new();
    let media = dir.0.join("media");
    std::fs::create_dir(&media).unwrap();
    let alias = dir.0.join("alias");
    std::os::windows::fs::symlink_dir(&media, &alias).expect("create test directory symlink");
    let mut s = fixture();
    s.base_dir = dir.0.clone();
    s.project.assets.values_mut().next().unwrap().path = "media/missing.mp4".into();
    let track = captions(&mut s);
    s.add_subtitle(&track);
    s.export_subtitles(alias.join("missing.mp4"), SubtitleFormat::Srt, track);
    settle(&mut s);
    assert!(s.status.starts_with("Error"), "{}", s.status);
    assert!(!media.join("missing.mp4").exists());
    std::fs::remove_dir(alias).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_missing_media_case_aliases_and_trailing_names_are_protected() {
    let dir = Scratch::new();
    let mut s = fixture();
    s.base_dir = dir.0.clone();
    let track = captions(&mut s);
    s.add_subtitle(&track);
    for name in ["CLIP.MP4", "clip.mp4.", "clip.mp4 ", "NUL.srt"] {
        let path = dir.0.join(name);
        s.export_subtitles(path.clone(), SubtitleFormat::Srt, track.clone());
        settle(&mut s);
        assert!(s.status.starts_with("Error"), "{}", s.status);
        assert!(!dir.0.join("clip.mp4").exists());
    }
}
