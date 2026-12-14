use shotcut::timeline::*;
#[test]
fn subtitle_content_survives_json_roundtrip() {
    let mut json = serde_json::to_value(Project::default()).unwrap();
    json["subtitle_tracks"] = serde_json::json!([{"id":"sub","name":"Captions","hidden":false,"locked":false,"cues":[{"id":"cue","start":3,"end":70,"text":"Hello \u{4e16}\u{754c}","style":{}}]}]);
    let p: Project = serde_json::from_value(json).unwrap();
    let saved = serde_json::to_value(p).unwrap();
    assert_eq!(
        saved["subtitle_tracks"][0]["cues"][0]["text"],
        "Hello \u{4e16}\u{754c}"
    );
}
#[test]
fn empty_fields_omitted_old_defaults_and_missing_cue_identity_rejected() {
    let p = Project::default();
    let json = serde_json::to_value(&p).unwrap();
    assert!(json.get("transitions").is_none());
    assert!(json.get("subtitle_tracks").is_none());
    assert_eq!(serde_json::from_value::<Project>(json.clone()).unwrap(), p);
    for field in ["id", "start", "end", "text"] {
        let mut raw = json.clone();
        raw["subtitle_tracks"] = serde_json::json!([{"id":"s","name":"s","hidden":false,"locked":false,"cues":[{"id":"c","start":0,"end":5,"text":"text"}]}]);
        raw["subtitle_tracks"][0]["cues"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(serde_json::from_value::<Project>(raw).is_err());
    }
}
#[test]
fn style_defaults_are_typed_and_serialized() {
    let style: TextStyle = serde_json::from_str("{}").unwrap();
    assert_eq!(style, TextStyle::default());
    assert_eq!(style.font_size, 36);
    assert_eq!(style.outline_width, 2);
    assert_eq!(style.color, [255, 255, 255, 255]);
    assert_eq!(style.outline_color, [0, 0, 0, 255]);
    assert_eq!(style.margin, 24);
    assert_eq!(style.font, TextFont::Sans);
    assert_eq!(style.anchor, TextAnchor::BottomCenter);
}
#[test]
fn actual_schema_two_subtitle_document_roundtrip_and_legacy_defaults() {
    use shotcut::document_io;
    use std::{fs, path::PathBuf};
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/subtitle-document-tests");
    fs::create_dir_all(&root).unwrap();
    let dir = Cleanup(root.join(format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
    fs::create_dir(&dir.0).unwrap();
    let path = dir.0.join("new.json");
    let mut p = Project::default();
    p.subtitle_tracks.push(SubtitleTrack {
        id: "s".into(),
        name: "Subtitles".into(),
        hidden: false,
        locked: false,
        cues: vec![SubtitleCue {
            id: "caption".into(),
            start: Frame(2),
            end: Frame(12),
            text: "\u{4e16}\u{754c}\nhello".into(),
            style: TextStyle::default(),
        }],
    });
    document_io::save_new(&path, &p).unwrap();
    let raw: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["schema_version"], 2);
    let (read, missing) = document_io::load(&path).unwrap();
    assert_eq!(read, p);
    assert!(missing.is_empty());
    let old = dir.0.join("old.json");
    fs::write(
        &old,
        serde_json::to_vec(&serde_json::json!({"schema_version":2,"project":Project::default()}))
            .unwrap(),
    )
    .unwrap();
    let (read, _) = document_io::load(&old).unwrap();
    assert!(read.transitions.is_empty());
    assert!(read.subtitle_tracks.is_empty());
    let migrated = Project::from_legacy(&shotcut::domain::Project::default()).unwrap();
    assert!(migrated.transitions.is_empty());
    assert!(migrated.subtitle_tracks.is_empty());
}
