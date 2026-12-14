use shotcut::mlt::export_xml;
use shotcut::timeline::*;

fn project() -> Project {
    let mut p = Project::default();
    let id = AssetId::new("media").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "av.mp4".into(),
            duration: Frame(300),
            duration_rate: p.profile.frame_rate,
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: p.profile.frame_rate,
                time_base: Rate::new(1, 30).unwrap(),
                start_pts: 0,
            }),
            audio: Some(AudioInfo {
                stream_index: 1,
                codec: "aac".into(),
                sample_rate: 48000,
                channels: 2,
                time_base: Rate::new(1, 48000).unwrap(),
                start_pts: 0,
            }),
            still_image: false,
        },
    );
    let mut video = Track::new("video", "V1", TrackKind::Video);
    for (name, start, source) in [("first", 0, 7), ("second", 20, 60)] {
        video.clips.push(Clip {
            id: name.into(),
            asset_id: id.clone(),
            start: Frame(start),
            in_frame: SourceFrame::new(source, 1).unwrap(),
            out_frame: SourceFrame::new(source + 20, 1).unwrap(),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(20)),
        });
    }
    p.tracks = vec![video, Track::new("audio", "A1", TrackKind::Audio)];
    p
}

// Scope cuts to their playlist: bin and background entries are not timeline cuts.
fn cuts<'a>(xml: &'a str, id: &str) -> Vec<&'a str> {
    let tag = format!(r#"<playlist id="{id}">"#);
    let (_, rest) = xml.split_once(&tag).expect("missing playlist");
    let (body, _) = rest.split_once("</playlist>").unwrap();
    body.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("<entry ") || line.starts_with("<blank "))
        .collect()
}

#[test]
fn exports_av_cuts_and_routes_audio_without_video() {
    let mut p = project();
    let mut audio = p.tracks[0].clips[0].clone();
    audio.id = "sound".into();
    p.tracks[1].clips.push(audio);
    let xml = export_xml(&p).unwrap();

    assert!(xml.contains(r#"<property name="resource">av.mp4</property>"#));
    assert_eq!(
        cuts(&xml, "main_bin"),
        [r#"<entry producer="producer0" in="0" out="299"/>"#]
    );
    assert_eq!(
        cuts(&xml, "playlist0"),
        [
            r#"<entry producer="producer0" in="7" out="26"/>"#,
            r#"<entry producer="producer0" in="60" out="79"/>"#,
        ]
    );
    assert_eq!(
        cuts(&xml, "playlist1"),
        [r#"<entry producer="producer0" in="7" out="26"/>"#]
    );
    assert!(xml.contains(r#"<track producer="playlist0"/>"#));
    assert!(xml.contains(r#"<track producer="playlist1" hide="video"/>"#));
    assert!(xml.contains(r#"<tractor id="tractor0" in="0" out="39">"#));
}

#[test]
fn exports_one_complete_mlt_document() {
    use quick_xml::{Reader, events::Event};
    let xml = export_xml(&project()).unwrap();
    let mut reader = Reader::from_str(&xml);
    let mut depth = 0usize;
    let mut saw_root = false;
    loop {
        match reader.read_event().unwrap() {
            Event::Start(tag) => {
                if depth == 0 {
                    assert!(!saw_root, "multiple roots");
                    assert_eq!(tag.name().as_ref(), b"mlt");
                    saw_root = true;
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            Event::Eof => break,
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            Event::Text(text) if depth == 0 => assert!(text.iter().all(u8::is_ascii_whitespace)),
            event => assert!(depth > 0, "unexpected event outside mlt: {event:?}"),
        }
    }
    assert!(saw_root);
    assert_eq!(depth, 0, "unclosed elements at EOF");
}
#[test]
fn escapes_unicode_resource_paths_and_track_names_once() {
    let mut p = project();
    p.assets.values_mut().next().unwrap().path = r"media\Hà Nội & Huế.mp4".into();
    p.tracks[0].name = r#"<Cảnh> & "B's""#.into();
    let xml = export_xml(&p).unwrap();
    assert!(xml.contains(r#"<property name="resource">media/Hà Nội &amp; Huế.mp4</property>"#));
    assert!(xml.contains(
        r#"<property name="shotcut:name">&lt;Cảnh&gt; &amp; &quot;B&apos;s&quot;</property>"#
    ));
}
#[test]
fn preserves_selected_media_streams() {
    let mut p = project();
    let asset = p.assets.values_mut().next().unwrap();
    asset.audio.as_mut().unwrap().stream_index = 4;
    asset.video.as_mut().unwrap().stream_index = 2;
    let xml = export_xml(&p).unwrap();
    let producer = xml.split_once("</producer>").unwrap().0;
    assert!(producer.contains(r#"<property name="audio_index">4</property>"#));
    assert!(producer.contains(r#"<property name="video_index">2</property>"#));
}
#[test]
fn rejects_control_characters_and_carriage_returns_in_track_names() {
    for name in ["A\u{1}B", "A\rB"] {
        let mut p = project();
        p.tracks[0].name = name.into();
        assert!(export_xml(&p).is_err(), "accepted track name {name:?}");
    }
}
#[test]
fn explicitly_rejects_clip_audio_muted_by_detach() {
    let mut p = project();
    p.tracks[0].clips[0].effects.audio_muted = true;
    validate(&p).unwrap();
    let err = export_xml(&p).unwrap_err().to_lowercase();
    assert!(err.contains("mute") || err.contains("detach"), "{err}");
}
#[test]
fn preserves_track_visibility_mute_and_lock() {
    let mut p = project();
    p.tracks[0].locked = true;
    for (hidden, muted, hide) in [
        (true, false, "video"),
        (false, true, "audio"),
        (true, true, "both"),
    ] {
        p.tracks[0].hidden = hidden;
        p.tracks[0].muted = muted;
        let xml = export_xml(&p).unwrap();
        assert!(xml.contains(&format!(r#"<track producer="playlist0" hide="{hide}"/>"#)));
        let (_, playlist) = xml.split_once(r#"<playlist id="playlist0">"#).unwrap();
        let (playlist, _) = playlist.split_once("</playlist>").unwrap();
        assert!(playlist.contains(r#"<property name="shotcut:locked">1</property>"#));
    }
}
#[test]
fn preserves_rational_profile_frame_rate() {
    let mut p = project();
    p.profile.frame_rate = Rate::new(30000, 1001).unwrap();
    let xml = export_xml(&p).unwrap();
    assert!(xml.contains(r#"frame_rate_num="30000" frame_rate_den="1001""#));
}
#[test]
fn orders_unsorted_cuts_and_preserves_gaps_and_single_frame_out() {
    let mut p = project();
    let clips = &mut p.tracks[0].clips;
    clips[0].start = Frame(4);
    clips[1].start = Frame(30);
    clips[1].out_frame = SourceFrame::new(61, 1).unwrap();
    clips[1].effects = Effects::neutral(Frame(1));
    clips.reverse();
    validate(&p).unwrap();

    let xml = export_xml(&p).unwrap();
    assert_eq!(
        cuts(&xml, "playlist0"),
        [
            r#"<blank length="4"/>"#,
            r#"<entry producer="producer0" in="7" out="26"/>"#,
            r#"<blank length="6"/>"#,
            r#"<entry producer="producer0" in="60" out="60"/>"#,
        ]
    );
    assert!(xml.contains(r#"<tractor id="tractor0" in="0" out="30">"#));
}

#[test]
fn refuses_unsupported_filters_instead_of_dropping_them() {
    let mut p = project();
    p.tracks[0].clips[1].effects.blur = 4;
    validate(&p).unwrap();
    let err = export_xml(&p).unwrap_err();
    assert!(err.contains("effect") || err.contains("filter"), "{err}");
}

#[test]
fn refuses_clip_transitions_instead_of_exporting_straight_cuts() {
    let p = apply(
        &project(),
        Edit::AddTransition {
            transition: Transition {
                id: "fade".into(),
                left_clip: "first".into(),
                right_clip: "second".into(),
                duration: Frame(5),
                kind: TransitionKind::Crossfade,
            },
        },
    )
    .unwrap();
    let err = export_xml(&p).unwrap_err();
    assert!(err.contains("transition"), "{err}");
}
