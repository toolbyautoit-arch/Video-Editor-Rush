use shotcut::{
    document_io,
    media::Toolchain,
    studio::{ExtraSelection, Selection, Studio},
    timeline::*,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/media-bins-studio-tests");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture: {e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn id(s: &str) -> AssetId {
    AssetId::new(s).unwrap()
}
fn bin(id: &str, name: &str) -> MediaBin {
    MediaBin {
        id: id.into(),
        name: name.into(),
    }
}
fn range() -> SourceRange {
    SourceRange {
        in_frame: SourceFrame::new(1, 2).unwrap(),
        out_frame: SourceFrame::new(92, 2).unwrap(),
    }
}
fn fixture() -> Project {
    let mut p = Project::default();
    p.assets.insert(
        id("source"),
        Asset {
            path: "source.mp4".into(),
            duration: Frame(240),
            duration_rate: Rate::new(24, 1).unwrap(),
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: Rate::new(24, 1).unwrap(),
                time_base: Rate::new(1, 24).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    p.assets.insert(
        id("unused"),
        Asset {
            path: "missing.mp4".into(),
            ..p.assets[&id("source")].clone()
        },
    );
    p.source_ranges.insert(id("source"), range());
    p.tracks[0].clips.push(Clip {
        id: "existing".into(),
        asset_id: id("source"),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(60),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(60)),
    });
    let mut second = p.tracks[0].clips[0].clone();
    second.id = "neighbor".into();
    second.start = Frame(50);
    p.tracks[0].clips.push(second);
    p.transitions.push(Transition {
        id: "edge".into(),
        left_clip: "existing".into(),
        right_clip: "neighbor".into(),
        duration: Frame(10),
        kind: TransitionKind::Crossfade,
    });
    p.markers.push(Marker {
        at: Frame(4),
        label: "marker".into(),
    });
    p.notes = "keep notes".into();
    let mut track = SubtitleTrack::new("sub", "Captions");
    track.cues.push(SubtitleCue {
        id: "cue".into(),
        start: Frame(2),
        end: Frame(10),
        text: "Keep 世界".into(),
        style: TextStyle::default(),
    });
    p.subtitle_tracks.push(track);
    p
}
fn poll_until(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        s.poll();
        if done(s) {
            return;
        }
        assert!(Instant::now() < deadline, "async deadline: {}", s.status);
        thread::sleep(Duration::from_millis(5));
    }
}
fn open_clean(base: &Path, p: &Project, tools: Option<Toolchain>) -> Studio {
    let path = base.join("seed.json");
    document_io::save_new(&path, p).unwrap();
    let mut s = Studio::new(tools, base.into());
    s.open(path);
    poll_until(&mut s, |s| s.status != "Opening project");
    assert!(s.status.starts_with("Project opened"), "{}", s.status);
    assert_eq!(&s.project, p);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
    s.selected = Some(Selection {
        track: "track-1".into(),
        clip: "existing".into(),
    });
    s.selected_track = "track-1".into();
    s.playhead = 7;
    s
}
#[derive(Debug, PartialEq)]
struct State {
    project: Project,
    selected: Option<Selection>,
    extra: Option<ExtraSelection>,
    track: String,
    playhead: i64,
    base: PathBuf,
    path: Option<PathBuf>,
    missing: Vec<PathBuf>,
    dirty: bool,
    undo: bool,
    redo: bool,
    stamp: (u64, u64),
}
fn state(s: &Studio) -> State {
    State {
        project: s.project.clone(),
        selected: s.selected.clone(),
        extra: s.extra_selection().cloned(),
        track: s.selected_track.clone(),
        playhead: s.playhead,
        base: s.base_dir.clone(),
        path: s.document_path.clone(),
        missing: s.missing.clone(),
        dirty: s.dirty,
        undo: s.can_undo(),
        redo: s.can_redo(),
        stamp: s.gesture_stamp(),
    }
}
fn save(s: &mut Studio, path: PathBuf) {
    s.save(path);
    poll_until(s, |s| !s.saving);
    assert!(s.status.starts_with("Project saved"), "{}", s.status);
}

#[test]
fn bin_commands_are_single_undoable_metadata_transactions() {
    let d = Scratch::new();
    fs::write(d.0.join("source.mp4"), b"never change media").unwrap();
    let mut s = open_clean(&d.0, &fixture(), None);
    let initial = state(&s);
    let mut history = vec![s.project.clone()];
    let a = s.create_media_bin(" first ".into()).unwrap();
    history.push(s.project.clone());
    let b = s.create_media_bin("second".into()).unwrap();
    history.push(s.project.clone());
    s.rename_media_bin(a.clone(), " renamed ".into());
    history.push(s.project.clone());
    assert_eq!(s.project.media_bin(&a).unwrap().name, "renamed");
    s.set_asset_bin(id("source"), Some(a.clone()));
    history.push(s.project.clone());
    s.set_asset_bin(id("source"), Some(b.clone()));
    history.push(s.project.clone());
    assert_eq!(s.project.asset_bins.len(), 1);
    assert_eq!(s.project.asset_bin(&id("source")).unwrap().unwrap().id, b);
    s.set_asset_bin(id("source"), None);
    history.push(s.project.clone());
    s.set_asset_bin(id("source"), Some(a.clone()));
    history.push(s.project.clone());
    s.set_asset_bin(id("unused"), Some(a.clone()));
    history.push(s.project.clone());
    s.remove_media_bin(a);
    history.push(s.project.clone());
    assert!(s.project.asset_bins.is_empty());
    assert_eq!(s.project.assets, initial.project.assets);
    assert_eq!(s.project.tracks, initial.project.tracks);
    assert_eq!(s.project.source_ranges, initial.project.source_ranges);
    assert_eq!(
        fs::read(d.0.join("source.mp4")).unwrap(),
        b"never change media"
    );
    for expected in history[..history.len() - 1].iter().rev() {
        assert!(s.can_undo());
        s.undo();
        assert_eq!(&s.project, expected);
        assert_eq!(s.selected, initial.selected);
        assert_eq!(s.extra_selection(), initial.extra.as_ref());
        assert_eq!(s.selected_track, initial.track);
        assert_eq!(s.playhead, initial.playhead);
    }
    assert!(!s.can_undo());
    assert!(!s.dirty);
    for expected in &history[1..] {
        s.redo();
        assert_eq!(&s.project, expected);
    }
    assert!(!s.can_redo());
    assert_eq!(s.base_dir, initial.base);
    assert_eq!(s.document_path, initial.path);
    assert_eq!(s.missing, initial.missing);
}

#[test]
fn bin_noops_and_errors_keep_redo_and_stamp() {
    let d = Scratch::new();
    let mut p = fixture();
    p.media_bins = vec![bin("a", "News")];
    p.asset_bins.insert(id("source"), "a".into());
    let mut s = open_clean(&d.0, &p, None);
    s.select_subtitle("sub", "cue");
    s.edit(Edit::SetNotes {
        notes: "redo branch".into(),
    });
    s.undo();
    let before = state(&s);
    assert!(s.can_redo());
    s.rename_media_bin("a".into(), " News ".into());
    assert_eq!(state(&s), before);
    s.set_asset_bin(id("source"), Some("a".into()));
    assert_eq!(state(&s), before);
    s.set_asset_bin(id("unused"), None);
    assert_eq!(state(&s), before);
    for action in 0..7 {
        match action {
            0 => s.rename_media_bin("absent".into(), "name".into()),
            1 => s.remove_media_bin("absent".into()),
            2 => s.set_asset_bin(id("absent"), None),
            3 => s.set_asset_bin(id("source"), Some("absent".into())),
            4 => {
                assert_eq!(s.create_media_bin("News".into()), None);
            }
            5 => s.rename_media_bin("a".into(), "bad\nname".into()),
            _ => {
                assert_eq!(s.create_media_bin(" ".into()), None);
            }
        }
        assert!(s.status.starts_with("Error:"), "{}", s.status);
        assert_eq!(state(&s), before);
    }
    s.create_media_bin("new".into()).unwrap();
    assert!(!s.can_redo());
    assert_ne!(s.gesture_stamp(), before.stamp);
}

#[test]
fn bin_batch_failure_is_atomic() {
    let d = Scratch::new();
    let mut s = open_clean(&d.0, &fixture(), None);
    s.edit(Edit::SetNotes {
        notes: "redo".into(),
    });
    s.undo();
    let before = state(&s);
    s.edit(Edit::Batch(vec![
        Edit::AddMediaBin { bin: bin("a", "A") },
        Edit::SetAssetBin {
            asset_id: id("unknown"),
            bin: Some("a".into()),
        },
    ]));
    assert!(s.status.starts_with("Error:"));
    assert_eq!(state(&s), before);
    s.edit(Edit::Batch(vec![
        Edit::AddMediaBin { bin: bin("a", "A") },
        Edit::AddMediaBin { bin: bin("a", "B") },
    ]));
    assert!(s.status.starts_with("Error:"));
    assert_eq!(state(&s), before);
    s.edit(Edit::Batch(vec![
        Edit::AddMediaBin { bin: bin("a", "A") },
        Edit::SetAssetBin {
            asset_id: id("source"),
            bin: Some("a".into()),
        },
    ]));
    let after = s.project.clone();
    assert!(!s.can_redo());
    s.undo();
    assert_eq!(s.project, before.project);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project, after);
    let noop = Edit::RenameMediaBin {
        bin: "a".into(),
        name: "A".into(),
    };
    assert_eq!(
        apply(&after, Edit::Batch(vec![noop.clone(); 256])).unwrap(),
        after
    );
    assert!(matches!(
        apply(&after, Edit::Batch(vec![noop.clone(); 257])),
        Err(Error::Limit(_))
    ));
    let mut nested = noop;
    for _ in 0..8 {
        nested = Edit::Batch(vec![nested]);
    }
    assert_eq!(apply(&after, nested.clone()).unwrap(), after);
    let stable = state(&s);
    s.edit(Edit::Batch(vec![nested]));
    assert!(s.status.starts_with("Error:"));
    assert_eq!(state(&s), stable);
}

#[test]
fn bin_mutators_are_guarded_while_saving() {
    let d = Scratch::new();
    let mut p = fixture();
    p.media_bins.push(bin("a", "A"));
    let mut s = open_clean(&d.0, &p, None);
    s.edit(Edit::SetNotes {
        notes: "redo".into(),
    });
    s.undo();
    s.saving = true;
    let before = state(&s);
    for action in 0..4 {
        match action {
            0 => {
                assert_eq!(s.create_media_bin("B".into()), None);
            }
            1 => s.rename_media_bin("a".into(), "B".into()),
            2 => s.remove_media_bin("a".into()),
            _ => s.set_asset_bin(id("source"), Some("a".into())),
        }
        assert_eq!(state(&s), before);
        assert!(s.saving);
        assert!(s.status.starts_with("Error:"), "{}", s.status);
    }
    s.saving = false;
}

#[test]
fn bin_ids_never_reuse_lifetime_or_loaded_reservations() {
    let d = Scratch::new();
    let mut s = Studio::new(None, d.0.clone());
    let mut ids = HashSet::new();
    let a = s.create_media_bin("A".into()).unwrap();
    assert!(ids.insert(a));
    s.undo();
    let b = s.create_media_bin("B".into()).unwrap();
    assert!(ids.insert(b.clone()));
    s.remove_media_bin(b);
    let c = s.create_media_bin("C".into()).unwrap();
    assert!(ids.insert(c));
    s.new_project();
    let e = s.create_media_bin("E".into()).unwrap();
    assert!(ids.insert(e));
    let mut p = fixture();
    // Reserve a run of allocator-shaped IDs, without asserting the generated sequence.
    p.media_bins = (1..=64)
        .map(|i| bin(&format!("studio-bin-{i}"), &format!("loaded {i}")))
        .collect();
    p.assets
        .insert(id("studio-bin-65"), p.assets[&id("source")].clone());
    p.tracks[0].id = "studio-bin-66".into();
    p.tracks[0].clips[0].id = "studio-bin-67".into();
    // Renaming a clip for cross-kind reservation must preserve its transition edge.
    p.transitions[0].left_clip = p.tracks[0].clips[0].id.clone();
    validate(&p).expect("loaded ID reservations must form a valid project");
    let loaded = d.0.join("loaded.json");
    document_io::save_new(&loaded, &p).unwrap();
    s.open(loaded);
    poll_until(&mut s, |s| s.status != "Opening project");
    assert!(s.status.starts_with("Project opened"), "{}", s.status);
    let reserved: HashSet<_> = (1..=67).map(|i| format!("studio-bin-{i}")).collect();
    let fresh = s.create_media_bin("Fresh".into()).unwrap();
    assert!(!reserved.contains(&fresh));
    assert!(ids.insert(fresh));
    s.new_project();
    let after_new = s.create_media_bin("After New".into()).unwrap();
    assert!(!reserved.contains(&after_new));
    assert!(ids.insert(after_new));
}

#[test]
fn bins_savepoint_open_new_and_cross_base_history() {
    let d = Scratch::new();
    let child = d.0.join("child");
    fs::create_dir(&child).unwrap();
    fs::write(child.join("source.mp4"), b"source").unwrap();
    let mut s = open_clean(&child, &fixture(), None);
    let original = s.project.clone();
    let b = s.create_media_bin("Save me".into()).unwrap();
    s.set_asset_bin(id("source"), Some(b));
    let expected = s.project.clone();
    let same = child.join("same.json");
    save(&mut s, same.clone());
    assert!(!s.dirty);
    assert!(s.can_undo());
    s.undo();
    assert!(s.dirty);
    s.redo();
    assert!(!s.dirty);
    assert_eq!(s.project, expected);
    let bytes = fs::read(&same).unwrap();
    let before = state(&s);
    s.save(same.clone());
    poll_until(&mut s, |s| !s.saving);
    assert!(s.status.starts_with("Error saving:"), "{}", s.status);
    assert_eq!(state(&s), before);
    assert_eq!(fs::read(same).unwrap(), bytes);
    s.copy();
    assert!(s.can_paste());
    let ancestor = d.0.join("ancestor.json");
    save(&mut s, ancestor.clone());
    let mut rebased = expected.clone();
    for a in rebased.assets.values_mut() {
        a.path = Path::new("child").join(&a.path);
    }
    assert_eq!(s.project, rebased);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo() && !s.can_paste());
    assert_eq!(
        s.base_dir.canonicalize().unwrap(),
        d.0.canonicalize().unwrap()
    );
    assert_eq!(fs::read(child.join("source.mp4")).unwrap(), b"source");
    s.new_project();
    assert!(s.project.media_bins.is_empty() && s.project.asset_bins.is_empty());
    assert!(!s.can_undo() && !s.can_redo());
    s.open(ancestor);
    poll_until(&mut s, |s| s.status != "Opening project");
    assert!(s.status.starts_with("Project opened"));
    assert_eq!(s.project, rebased);
    assert!(!s.dirty && !s.can_undo() && !s.can_redo());
    assert_eq!(original.source_ranges, s.project.source_ranges);
}

fn pcm(path: &Path) {
    let data_len = 4800u32 * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&48000u32.to_le_bytes());
    bytes.extend_from_slice(&96000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..4800 {
        let sample: i16 = if i % 100 < 50 { 1200 } else { -1200 };
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn imports_default_unfiled_and_do_not_retarget_existing_assets() {
    let d = Scratch::new();
    let wave = d.0.join("tone.wav");
    pcm(&wave);
    let bytes = fs::read(&wave).unwrap();
    let tools = Toolchain::discover()
        .expect("real PCM import coverage requires configured FFmpeg/ffprobe; never skip");
    let mut p = fixture();
    // This is an import contract, not a missing-clip preview test. Keep duration zero
    // so asynchronous preview errors cannot overwrite import completion status.
    p.tracks[0].clips.clear();
    p.transitions.clear();
    p.subtitle_tracks.clear();
    p.media_bins.push(bin("a", "Existing"));
    p.asset_bins.insert(id("source"), "a".into());
    let mut s = open_clean(&d.0, &p, Some(tools));
    s.import(wave.clone());
    s.rename_media_bin("a".into(), "Edited while probe queued".into());
    let b = s.create_media_bin("New while probing".into()).unwrap();
    s.set_asset_bin(id("source"), Some(b));
    let before = s.project.clone();
    poll_until(&mut s, |s| {
        s.project.assets.len() != before.assets.len() || s.status.starts_with("Error importing")
    });
    assert_eq!(
        s.project.assets.len(),
        before.assets.len() + 1,
        "{}",
        s.status
    );
    let new_id = s
        .project
        .assets
        .keys()
        .find(|a| !before.assets.contains_key(*a))
        .unwrap()
        .clone();
    assert_eq!(s.project.asset_bin(&new_id).unwrap(), None);
    assert!(s.project.assets[&new_id].audio.is_some());
    let mut expected = before.clone();
    expected
        .assets
        .insert(new_id.clone(), s.project.assets[&new_id].clone());
    assert_eq!(s.project, expected);
    s.undo();
    assert_eq!(s.project, before);
    s.redo();
    assert_eq!(s.project, expected);
    let stable = state(&s);
    s.import(wave.clone());
    poll_until(&mut s, |s| s.status != "Importing media");
    assert_eq!(s.status, "Media already imported");
    assert_eq!(state(&s), stable);
    let bad = d.0.join("bad.wav");
    fs::write(&bad, b"not media").unwrap();
    s.import(bad);
    poll_until(&mut s, |s| s.status != "Importing media");
    assert!(s.status.starts_with("Error importing:"), "{}", s.status);
    assert_eq!(state(&s), stable);
    assert_eq!(fs::read(&wave).unwrap(), bytes);
    // FIFO save is a finite public-worker barrier, not a claim about exact cancellation timing.
    s.import(wave);
    s.new_project();
    save(&mut s, d.0.join("after-new.json"));
    assert_eq!(s.project, Project::default());
    assert!(!s.can_undo());
}

#[test]
fn import_without_tools_preserves_bins_and_redo() {
    let d = Scratch::new();
    let wave = d.0.join("tone.wav");
    pcm(&wave);
    let mut p = fixture();
    p.media_bins.push(bin("a", "A"));
    let mut s = open_clean(&d.0, &p, None);
    s.create_media_bin("redo".into()).unwrap();
    s.undo();
    let before = state(&s);
    s.import(wave);
    poll_until(&mut s, |s| s.status != "Importing media");
    assert!(s.status.starts_with("Error importing:"));
    assert_eq!(state(&s), before);
}

#[test]
fn bin_edits_preserve_placement_and_source_ranges() {
    let d = Scratch::new();
    let mut s = open_clean(&d.0, &fixture(), None);
    let before = state(&s);
    let b = s.create_media_bin("A".into()).unwrap();
    s.set_asset_bin(id("source"), Some(b.clone()));
    s.rename_media_bin(b.clone(), "B".into());
    s.set_asset_bin(id("source"), None);
    s.remove_media_bin(b);
    let after = state(&s);
    assert_eq!(after.project, before.project);
    assert_eq!(after.selected, before.selected);
    assert_eq!(after.extra, before.extra);
    assert_eq!(after.track, before.track);
    assert_eq!(after.playhead, before.playhead);
    assert_eq!(after.base, before.base);
    assert_eq!(after.path, before.path);
    assert_eq!(after.missing, before.missing);
    let original = s.project.clone();
    s.append(id("source"));
    let appended = s.selected_clip().unwrap().clone();
    assert_eq!(appended.start, Frame(110));
    assert_eq!(
        (appended.in_frame, appended.out_frame),
        (range().in_frame, range().out_frame)
    );
    assert_eq!(appended.speed, Rate::new(1, 1).unwrap());
    assert_eq!(appended.duration().unwrap(), Frame(46));
    assert_eq!(appended.effects, Effects::neutral(Frame(46)));
    assert_eq!(s.project.tracks[0].clips[0], original.tracks[0].clips[0]);
    s.undo();
    assert_eq!(s.project, original);
    s.insert_asset_at(id("source"), "track-1".into(), Frame(120));
    let inserted = s.selected_clip().unwrap();
    assert_eq!(
        (inserted.in_frame, inserted.out_frame),
        (range().in_frame, range().out_frame)
    );
    assert_eq!(inserted.start, Frame(120));
    assert_eq!(inserted.effects, appended.effects);
    assert_eq!(inserted.speed, appended.speed);
    assert_eq!(inserted.asset_id, appended.asset_id);
    s.undo();
    assert_eq!(s.project, original);
}
