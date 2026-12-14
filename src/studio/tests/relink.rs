use super::*;

fn ready() -> (Studio, Receiver<Job>, AssetId) {
    let (mut s, rx) = queued();
    s.tools = Some(Toolchain {
        ffmpeg: "unused".into(),
        ffprobe: "unused".into(),
    });
    let id = AssetId::new("source").unwrap();
    s.project.assets.insert(id.clone(), asset());
    s.saved_project = s.project.clone();
    (s, rx, id)
}
fn completed(j: &Job, project: Project, missing: Vec<PathBuf>) -> Done {
    let Work::Relink {
        asset,
        original,
        base,
        ..
    } = &j.work
    else {
        panic!("relink job")
    };
    Done::Relink {
        asset: asset.clone(),
        original: original.clone(),
        base: base.clone(),
        result: Ok(Relinked { project, missing }),
    }
}
#[test]
fn path_only_commit_history_diagnostics_and_preview() {
    let (mut s, rx, id) = ready();
    s.missing = vec!["old".into(), "old".into()];
    let before = s.project.clone();
    let revision = s.revision;
    s.relink(id.clone(), "replacement.mp4".into());
    assert!(s.relinking());
    let j = rx.try_recv().unwrap();
    let mut expected = before.clone();
    expected.assets.get_mut(&id).unwrap().path = "replacement.mp4".into();
    reply(
        &s,
        &j,
        completed(&j, expected.clone(), vec!["unrelated".into()]),
    );
    s.poll();
    assert!(!s.relinking());
    assert_eq!(s.project, expected);
    assert_eq!(s.revision, revision + 1);
    assert_eq!(s.undo.len(), 1);
    assert!(s.dirty);
    assert_eq!(s.missing, vec![PathBuf::from("unrelated")]);
    s.undo();
    assert_eq!(s.project, before);
    assert_eq!(s.missing, vec![PathBuf::from("old"), PathBuf::from("old")]);
    assert!(!s.dirty);
    s.redo();
    assert_eq!(s.project, expected);
    assert_eq!(s.missing, vec![PathBuf::from("unrelated")]);
}
#[test]
fn no_op_and_non_path_mutation_do_not_commit() {
    for malicious in [false, true] {
        let (mut s, rx, id) = ready();
        let before = s.project.clone();
        s.relink(id, "replacement.mp4".into());
        let j = rx.try_recv().unwrap();
        let mut result = before.clone();
        if malicious {
            result.notes = "must not leak".into();
        }
        reply(
            &s,
            &j,
            completed(&j, result, vec!["must not install".into()]),
        );
        s.poll();
        assert_eq!(s.project, before);
        assert_eq!(s.revision, 0);
        assert!(!s.dirty && !s.can_undo() && s.missing.is_empty());
    }
}
#[test]
fn start_errors_are_distinct_and_never_latch() {
    let mut messages = std::collections::HashSet::new();
    for mode in 0..5 {
        let (mut s, rx, mut id) = ready();
        match mode {
            0 => s.tools = None,
            1 => s.saving = true,
            2 => s.exporting = true,
            3 => id = AssetId::new("unknown").unwrap(),
            _ => {
                s.relink(id.clone(), "first".into());
                let _ = rx.try_recv().unwrap();
            }
        }
        let before = s.project.clone();
        s.relink(id, "second".into());
        assert_eq!(s.project, before);
        assert!(rx.try_recv().is_err());
        assert_eq!(s.relinking(), mode == 4);
        assert!(s.status.starts_with("Cannot reconnect source: "));
        messages.insert(s.status.clone());
    }
    assert_eq!(messages.len(), 5);
}
#[test]
fn pending_guards_cancel_and_old_reply_preserves_new_ticket() {
    let (mut s, rx, id) = ready();
    s.relink(id.clone(), "first".into());
    let old = rx.try_recv().unwrap();
    let Work::Relink { cancel, .. } = &old.work else {
        panic!()
    };
    s.save("save.json".into());
    s.export("export.mp4".into());
    assert!(rx.try_recv().is_err());
    assert!(!s.saving && !s.exporting);
    s.edit(Edit::SetNotes {
        notes: "edit".into(),
    });
    assert!(cancel.is_cancelled());
    assert!(!s.relinking());
    s.undo();
    s.relink(id, "second".into());
    let new = rx.try_recv().unwrap();
    let status = s.status.clone();
    reply(&s, &old, completed(&old, s.project.clone(), vec![]));
    s.poll();
    assert!(s.relinking());
    assert_eq!(s.status, status);
    reply(&s, &new, completed(&new, s.project.clone(), vec![]));
    s.poll();
    assert!(!s.relinking());
}
#[test]
fn precise_provenance_rejects_revision_ticket_target_base_and_original() {
    for mode in 0..6 {
        let (mut s, rx, id) = ready();
        s.relink(id.clone(), "replacement".into());
        let j = rx.try_recv().unwrap();
        let mut out = s.project.clone();
        out.assets.get_mut(&id).unwrap().path = "replacement".into();
        let mut done = completed(&j, out, vec![]);
        let mut revision = j.revision;
        let mut ticket = j.ticket;
        let mut generation = j.generation;
        if let Done::Relink {
            asset,
            original,
            base,
            ..
        } = &mut done
        {
            match mode {
                0 => revision += 1,
                1 => ticket += 1,
                2 => *asset = AssetId::new("wrong").unwrap(),
                3 => *base = "wrong".into(),
                4 => original.duration.0 += 1,
                _ => generation += 1,
            }
        }
        let before = s.project.clone();
        s.accept_reply(Reply {
            generation,
            revision,
            ticket,
            done,
        });
        assert_eq!(s.project, before);
        assert!(!s.can_undo() && !s.dirty);
    }
}
#[test]
fn queue_full_and_disconnected_retry_does_not_latch() {
    let (mut s, rx, id) = ready();
    for n in 0..IO_CAPACITY {
        s.import(format!("{n}.mp4").into());
    }
    s.relink(id.clone(), "replacement".into());
    assert!(!s.relinking());
    assert!(s.status.contains("queue"));
    drop(rx);
    s.relink(id, "replacement".into());
    assert!(!s.relinking());
}

#[test]
fn strict_metadata_equality_ignores_only_path() {
    let mut original = asset();
    original.audio = Some(timeline::AudioInfo {
        stream_index: 3,
        codec: "pcm_s16le".into(),
        sample_rate: 48000,
        channels: 2,
        time_base: Rate { num: 1, den: 48000 },
        start_pts: -17,
    });
    let mut same = original.clone();
    same.path = "other".into();
    assert!(crate::studio::relink::compatible(&original, &same));
    for mode in 0..17 {
        let mut other = same.clone();
        match mode {
            0 => other.duration.0 += 1,
            1 => other.duration.0 -= 1,
            2 => other.duration_rate.num += 1,
            3 => other.still_image = true,
            4 => other.video = None,
            5 => other.audio = None,
            6 => other.video.as_mut().unwrap().stream_index += 1,
            7 => other.video.as_mut().unwrap().width += 1,
            8 => other.video.as_mut().unwrap().height += 1,
            9 => other.video.as_mut().unwrap().frame_rate.num += 1,
            10 => other.video.as_mut().unwrap().time_base.den += 1,
            11 => other.video.as_mut().unwrap().start_pts += 1,
            12 => other.audio.as_mut().unwrap().stream_index += 1,
            13 => other.audio.as_mut().unwrap().codec = "aac".into(),
            14 => other.audio.as_mut().unwrap().sample_rate += 1,
            15 => other.audio.as_mut().unwrap().channels += 1,
            _ => other.audio.as_mut().unwrap().start_pts += 1,
        }
        assert!(
            !crate::studio::relink::compatible(&original, &other),
            "mode {mode}"
        );
    }
    original.video = None;
    original.duration = Frame(6001);
    original.duration_rate = Rate { num: 48000, den: 1 };
    let mut one_sample = original.clone();
    one_sample.duration = Frame(6002);
    assert!(!crate::studio::relink::compatible(&original, &one_sample));
    one_sample = original.clone();
    one_sample.audio.as_mut().unwrap().time_base.den += 1;
    assert!(!crate::studio::relink::compatible(&original, &one_sample));
}
#[test]
fn new_open_drop_cancel_owned_token_immediately() {
    for mode in 0..3 {
        let (mut s, rx, id) = ready();
        s.relink(id, "replacement".into());
        let j = rx.try_recv().unwrap();
        let Work::Relink { cancel, .. } = &j.work else {
            panic!()
        };
        match mode {
            0 => s.new_project(),
            1 => s.open("new.json".into()),
            _ => {
                drop(s);
                assert!(cancel.is_cancelled());
                continue;
            }
        }
        assert!(cancel.is_cancelled());
        assert!(!s.relinking());
    }
}
#[test]
fn saved_result_installs_rebased_observations() {
    let (mut s, rx, _) = ready();
    s.missing = vec!["old-base/missing".into()];
    s.save("new.json".into());
    let j = rx.try_recv().unwrap();
    reply(
        &s,
        &j,
        Done::Save(Ok(Saved {
            project: s.project.clone(),
            base: "new-base".into(),
            path: "new.json".into(),
            missing: vec!["new-base/missing".into()],
        })),
    );
    s.poll();
    assert_eq!(s.missing, vec![PathBuf::from("new-base/missing")]);
}
#[test]
fn path_success_and_history_clear_seeded_preview_and_ignore_old_reply() {
    let (mut s, rx, id) = ready();
    s.project.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id.clone(),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(30),
        speed: Rate { num: 1, den: 1 },
        effects: Effects::neutral(Frame(30)),
    });
    s.saved_project = s.project.clone();
    s.relink(id.clone(), "replacement".into());
    let j = rx.try_recv().unwrap();
    s.tools = None;
    let seed = || PreviewFrame {
        width: 1,
        height: 1,
        rgba: vec![255; 4],
    };
    s.preview = Some(seed());
    let old_request = s.request;
    let mut project = s.project.clone();
    project.assets.get_mut(&id).unwrap().path = "replacement".into();
    reply(&s, &j, completed(&j, project, vec![]));
    s.poll();
    assert!(s.preview.is_none());
    s.preview_slot.0.lock().unwrap().completed = Some(PreviewReply {
        generation: j.generation,
        revision: j.revision,
        request: old_request,
        result: Ok(seed()),
    });
    s.poll();
    assert!(s.preview.is_none());
    s.preview = Some(seed());
    s.undo();
    assert!(s.preview.is_none());
    s.preview = Some(seed());
    s.redo();
    assert!(s.preview.is_none());
}

#[test]
#[cfg(windows)]
fn sensitive_base_is_refused_before_probe_sentinel() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "controller-sensitive-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    std::fs::create_dir_all(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let canonical_root = root.canonicalize().unwrap();
    let executable = root.join("probe.exe");
    let output = std::process::Command::new("rustc")
        .args(["--edition=2024", "src/studio/tests/probe_fixture.rs", "-o"])
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tools = Toolchain {
        ffmpeg: executable.clone(),
        ffprobe: executable,
    };
    let mut exercised = 0;
    for suffix in [".", " "] {
        let ordinary = root.join(format!("sensitive{}", exercised));
        let base = canonical_root.join(format!("sensitive{}{suffix}", exercised));
        std::fs::create_dir_all(&ordinary).unwrap();
        std::fs::write(ordinary.join("probe.wav"), b"ordinary sibling").unwrap();
        if let Err(e) = std::fs::create_dir(&base)
            .and_then(|_| std::fs::write(base.join("probe.wav"), b"verbatim sensitive"))
        {
            eprintln!("CAPABILITY SKIP: distinct trailing {suffix:?} base unavailable: {e}");
            continue;
        }
        if std::fs::read(base.join("probe.wav")).unwrap()
            == std::fs::read(ordinary.join("probe.wav")).unwrap()
        {
            eprintln!("CAPABILITY SKIP: trailing {suffix:?} base aliases ordinary sibling");
            continue;
        }
        exercised += 1;
        let id = AssetId::new("sensitive").unwrap();
        let original = asset();
        let mut project = Project::default();
        project.assets.insert(id.clone(), original.clone());
        let result = crate::studio::relink::run_relink(
            (&id, &original, Path::new("probe.wav")),
            project,
            &base,
            &tools,
            &CancelToken::default(),
            || false,
        );
        let reason = result.err().expect("sensitive base must fail closed");
        assert!(
            reason.contains("cannot be safely represented for probing"),
            "unexpected refusal: {reason}"
        );
        assert!(
            !ordinary.join("probe.started").exists(),
            "probe launched against normalized ordinary sibling instead of refusing sensitive base"
        );
        assert!(
            !base.join("probe.started").exists(),
            "sensitive base must be refused BEFORE probing"
        );
    }
    eprintln!(
        "Sensitive full-path capability: {exercised}/2 distinct trailing-dot/space bases exercised"
    );
}

#[test]
#[cfg(windows)]
fn sensitive_probe_path_lexical_gate_checks_every_component() {
    use crate::studio::relink::checked_probe_path;
    for path in [
        r"\\?\D:\workspace\clip.wav",
        r"D:\workspace\clip.wav",
        r"\\?\c:\space inside\movie 1.wav",
        "\\\\?\\D:\\unicode-\u{a0}\\clip.wav",
    ] {
        let expected = path.strip_prefix(r"\\?\").unwrap_or(path);
        assert_eq!(
            checked_probe_path(Path::new(path)).unwrap(),
            PathBuf::from(expected)
        );
    }
    for path in [
        r"\\?\D:\base.\clip.wav",
        r"\\?\D:\base \clip.wav",
        r"\\?\D:\base\clip.",
        r"\\?\D:\base\clip ",
        r"\\?\UNC\host\share\file.wav",
        r"\\.\D:\file.wav",
        r"\\host\share\file.wav",
        r"\\?\D:file.wav",
        r"D:relative.wav",
        r"\\?\D:\base\clip.wav:stream",
        r"\\?\D:\base\\file.wav",
        r"\\?\D:\base\..\file.wav",
        r"\\?\D:\base/leaf.wav",
        r"\\?\D:\base\bad?.wav",
        r"\\?\D:\base\bad*.wav",
        r"\\?\D:\base\bad|.wav",
        r"\\?\D:\base\bad<.wav",
        r"\\?\D:\base\bad>.wav",
        "\\\\?\\D:\\base\\bad\".wav",
        "\\\\?\\D:\\base\\bad\u{1}.wav",
    ] {
        assert!(
            checked_probe_path(Path::new(path)).is_err(),
            "must reject {path:?}"
        );
    }
    for device in ["CON", "con", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .into_iter()
        .map(String::from)
        .chain(["COM", "LPT"].into_iter().flat_map(|prefix| {
            [
                "1", "2", "3", "4", "5", "6", "7", "8", "9", "\u{b9}", "\u{b2}", "\u{b3}",
            ]
            .into_iter()
            .map(move |n| format!("{prefix}{n}"))
        }))
    {
        for path in [
            format!(r"\\?\D:\{device}\clip.wav"),
            format!(r"\\?\D:\base\{device}.wav"),
            format!(r"\\?\D:\base\{device} .wav"),
        ] {
            assert!(
                checked_probe_path(Path::new(&path)).is_err(),
                "must reject {path:?}"
            );
        }
    }
    for component in [
        "COM0.wav",
        "COM10.wav",
        "LPT0.wav",
        "LPT10.wav",
        "CONcert.wav",
    ] {
        assert!(checked_probe_path(Path::new(&format!(r"\\?\D:\base\{component}"))).is_ok());
    }
}

#[test]
fn save_closeout_published_success_has_no_later_fallible_preparation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("controller-save-closeout-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    for remove_new_base in [true, false] {
        let old = root.join(format!("old-{remove_new_base}"));
        let new = root.join(format!("new-{remove_new_base}"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let mut project = Project::default();
        if remove_new_base {
            // Media must be inside both bases: old is a child of the save base.
            project
                .assets
                .insert(AssetId::new("missing").unwrap(), asset());
        }
        let base = if remove_new_base {
            new.clone()
        } else {
            old.clone()
        };
        let moved = root.join("published-moved");
        let result = workers::save_project(
            &new.join("saved.json"),
            &project,
            &base,
            || false,
            |path, project| {
                document_io::save_new(path, project).map_err(|e| e.to_string())?;
                if remove_new_base {
                    std::fs::rename(&new, &moved).unwrap();
                } else {
                    std::fs::remove_dir(&old).unwrap();
                }
                Ok(())
            },
        );
        assert!(if remove_new_base {
            moved.join("saved.json").exists()
        } else {
            new.join("saved.json").exists()
        });
        assert!(
            result.is_ok(),
            "published save incorrectly returned an ordinary failure: {:?}",
            result.err()
        );
    }
}
#[test]
fn save_closeout_diagnostics_and_preparation_failure_never_publish() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!(
            "controller-save-preparation-{}",
            std::process::id()
        ));
    std::fs::create_dir_all(root.join("child")).unwrap();
    let mut project = Project::default();
    project
        .assets
        .insert(AssetId::new("missing").unwrap(), asset());
    for cross in [false, true] {
        let base = if cross {
            root.join("child")
        } else {
            root.clone()
        };
        let out = root.join(format!("{cross}.json"));
        let saved = workers::save_project(
            &out,
            &project,
            &base,
            || false,
            |p, project| document_io::save_new(p, project).map_err(|e| e.to_string()),
        )
        .unwrap();
        let canonical = root.canonicalize().unwrap();
        assert_eq!(
            saved.missing,
            vec![if cross {
                canonical.join("child/clip.mp4")
            } else {
                canonical.join("clip.mp4")
            }]
        );
        assert!(out.exists());
    }
    project.assets.values_mut().next().unwrap().path = "../unsafe".into();
    let out = root.join("must-not-exist.json");
    let result = workers::save_project(
        &out,
        &project,
        &root,
        || false,
        |_, _| panic!("invalid diagnosis/preparation must not reach publication"),
    );
    assert!(result.is_err());
    assert!(!out.exists());
    std::fs::remove_dir_all(root).unwrap();
}
