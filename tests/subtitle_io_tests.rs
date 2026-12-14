use shotcut::subtitle_io::{self, ParsedCue, SubtitleFormat as F, SubtitleImport};
use shotcut::timeline::{Frame, Rate, SubtitleCue, SubtitleTrack, TextStyle};

fn rate() -> Rate {
    Rate::new(30_000, 1001).unwrap()
}
fn cue(start: i64, end: i64, text: &str, id: &str) -> SubtitleCue {
    SubtitleCue {
        id: id.into(),
        start: Frame(start),
        end: Frame(end),
        text: text.into(),
        style: TextStyle::default(),
    }
}
fn track(cues: Vec<SubtitleCue>) -> SubtitleTrack {
    SubtitleTrack {
        id: "t".into(),
        name: "captions".into(),
        hidden: true,
        locked: true,
        cues,
    }
}

#[test]
fn srt_bom_crlf_unicode_multiline_without_final_newline() {
    let p = subtitle_io::parse(
        "\u{feff}1\r\n00:00:01,001 --> 00:00:02,500\r\nXin chào\r\n世界".as_bytes(),
        F::Srt,
    )
    .unwrap();
    assert_eq!(
        p.cues,
        vec![ParsedCue {
            start_ms: 1001,
            end_ms: 2500,
            text: "Xin chào\n世界".into()
        }]
    );
    assert!(p.warnings.is_empty());
}

#[test]
fn vtt_header_ids_short_timestamps_notes_settings_and_tags() {
    let p = subtitle_io::parse(b"WEBVTT\n\nNOTE ignored\nsecret\n\ncue-id\n01:02.003 --> 01:03.004 align:start\n<b>A &amp; B</b> &#x1F600;\n", F::WebVtt).unwrap();
    assert_eq!(p.cues[0].start_ms, 62_003);
    assert_eq!(p.cues[0].text, "A & B 😀");
    assert!(p.warnings.iter().any(|w| w.contains("settings")));
    assert!(p.warnings.iter().any(|w| w.contains("markup")));
    assert!(p.warnings.iter().any(|w| w.contains("entit")));
}

#[test]
fn vtt_style_region_are_never_interpreted_silently() {
    let p = subtitle_io::parse(
        b"WEBVTT\n\nSTYLE\n::cue {color:red}\n\nREGION\nid:r\n\n00:00.000 --> 00:01.000\nx",
        F::WebVtt,
    )
    .unwrap();
    assert_eq!(p.cues[0].text, "x");
    assert_eq!(p.warnings.len(), 2);
}

#[test]
fn rejects_invalid_utf8_missing_header_and_bad_timestamp_components() {
    assert!(subtitle_io::parse(&[0xff], F::Srt).is_err());
    assert!(subtitle_io::parse(b"00:00.000 --> 00:01.000\nx", F::WebVtt).is_err());
    for bad in [
        "00:60:00,000",
        "00:00:60,000",
        "00:00:00,1000",
        "-1:00:00,000",
        "18446744073709551615:00:00,000",
        "00:00:00.000",
    ] {
        let text = format!("1\n{bad} --> 99:00:00,000\nx");
        let err = subtitle_io::parse(text.as_bytes(), F::Srt)
            .unwrap_err()
            .to_string();
        assert!(err.contains("line"), "{bad}: {err}");
    }
}

#[test]
fn rejects_empty_reversed_or_zero_duration_and_control_text() {
    for s in [
        "1\n00:00:02,000 --> 00:00:01,000\nx",
        "1\n00:00:01,000 --> 00:00:01,000\nx",
        "1\n00:00:00,000 --> 00:00:01,000\n   ",
        "1\n00:00:00,000 --> 00:00:01,000\na\0b",
    ] {
        assert!(subtitle_io::parse(s.as_bytes(), F::Srt).is_err(), "{s:?}");
    }
}

#[test]
fn scripts_unknown_markup_ass_and_invalid_numeric_entities_reject() {
    for text in [
        "<script>alert(1)</script>",
        "<img src=x>",
        "{\\an8}hello",
        "&#0;",
        "&#xD800;",
    ] {
        let s = format!("1\n00:00:00,000 --> 00:00:01,000\n{text}");
        assert!(subtitle_io::parse(s.as_bytes(), F::Srt).is_err(), "{text}");
    }
}

#[test]
fn entity_decoding_is_once_only_not_html_reinterpretation() {
    let p = subtitle_io::parse(
        b"1\n00:00:00,000 --> 00:00:01,000\n&lt;b&gt; &amp;lt; &quot; &#65;",
        F::Srt,
    )
    .unwrap();
    assert_eq!(p.cues[0].text, "<b> &lt; \" A");
}

#[test]
fn enforces_byte_cue_character_and_line_limits() {
    assert!(subtitle_io::parse(&vec![b'x'; 4 * 1024 * 1024 + 1], F::Srt).is_err());
    for text in ["a".repeat(8193), vec!["a"; 65].join("\n")] {
        let s = format!("1\n00:00:00,000 --> 00:00:01,000\n{text}");
        assert!(subtitle_io::parse(s.as_bytes(), F::Srt).is_err());
    }
    let s = "1\n00:00:00,000 --> 00:00:01,000\na\n\n".repeat(4097);
    assert!(subtitle_io::parse(s.as_bytes(), F::Srt).is_err());
}

#[test]
fn timeline_ceil_tiny_warning_stable_sort_and_fresh_ids() {
    let p = SubtitleImport {
        cues: vec![
            ParsedCue {
                start_ms: 1001,
                end_ms: 2002,
                text: "later".into(),
            },
            ParsedCue {
                start_ms: 1,
                end_ms: 2,
                text: "tiny".into(),
            },
            ParsedCue {
                start_ms: 1001,
                end_ms: 2002,
                text: "tie".into(),
            },
        ],
        warnings: vec![],
    };
    let (c, warnings) = subtitle_io::to_timeline_with_warnings(&p, rate(), "fresh").unwrap();
    assert_eq!((c[0].start, c[0].end), (Frame(1), Frame(2)));
    assert_eq!((c[1].start, c[1].end), (Frame(30), Frame(60)));
    assert_eq!(
        c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["tiny", "later", "tie"]
    );
    assert_eq!(c[0].id, "fresh-2");
    assert_eq!(c[1].style, TextStyle::default());
    assert!(warnings.iter().any(|w| w.contains("1 frame")));
    assert_eq!(
        subtitle_io::to_timeline(&p, rate(), "other").unwrap()[0].id,
        "other-2"
    );
}

#[test]
fn conversion_revalidates_public_input_and_rate_and_detects_overflow() {
    let mut p = SubtitleImport {
        cues: vec![ParsedCue {
            start_ms: 0,
            end_ms: u64::MAX,
            text: "x".into(),
        }],
        warnings: vec![],
    };
    assert!(
        subtitle_io::to_timeline(
            &p,
            Rate {
                num: u32::MAX,
                den: 1
            },
            "x"
        )
        .is_err()
    );
    assert!(subtitle_io::to_timeline(&p, Rate { num: 0, den: 1 }, "x").is_err());
    p.cues[0].end_ms = 0;
    assert!(subtitle_io::to_timeline(&p, rate(), "x").is_err());
}

#[test]
fn export_stable_sorted_renumbered_hidden_included_and_nearest_ms() {
    let t = track(vec![
        cue(30, 60, "later", "b"),
        cue(1, 2, "first", "a"),
        cue(30, 61, "tie", "c"),
    ]);
    let bytes = subtitle_io::encode(&t, rate(), F::Srt).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(
        text.starts_with("1\n00:00:00,033 --> 00:00:00,067\nfirst\n\n2\n00:00:01,001"),
        "{text}"
    );
    let p = subtitle_io::parse(&bytes, F::Srt).unwrap();
    assert_eq!(
        p.cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["first", "later", "tie"]
    );
    let c = subtitle_io::to_timeline(&p, rate(), "new").unwrap();
    assert!((c[0].start.0 - 1).abs() <= 1);
}

#[test]
fn export_ties_up_escapes_literal_markup_and_preserves_entities() {
    let t = track(vec![cue(1, 3, "<b> &amp; --> literal", "a")]);
    for f in [F::Srt, F::WebVtt] {
        let bytes = subtitle_io::encode(&t, Rate::new(2000, 1).unwrap(), f).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains(if f == F::Srt {
            "00:00:00,001 --> 00:00:00,002"
        } else {
            "00:00:00.001 --> 00:00:00.002"
        }));
        assert!(text.contains("&lt;b&gt; &amp;amp; --&gt; literal"));
        assert_eq!(
            subtitle_io::parse(&bytes, f).unwrap().cues[0].text,
            t.cues[0].text
        );
    }
}

#[test]
fn export_rejects_negative_invalid_or_blank_block_payload() {
    for c in [
        cue(-1, 1, "x", "a"),
        cue(0, 0, "x", "a"),
        cue(0, 1, "a\n\nb", "a"),
    ] {
        assert!(subtitle_io::encode(&track(vec![c]), rate(), F::WebVtt).is_err());
    }
}

#[test]
fn malformed_vtt_header_cannot_swallow_timing_lines() {
    let bytes = b"WEBVTT\n00:00.000 --> 00:01.000\nx";
    assert!(subtitle_io::parse(bytes, F::WebVtt).is_err());
}

#[test]
fn conversion_bounds_fresh_ids_and_counts_trailing_empty_lines() {
    let mut p = SubtitleImport {
        cues: vec![ParsedCue {
            start_ms: 0,
            end_ms: 1000,
            text: "x".into(),
        }],
        warnings: vec![],
    };
    assert!(subtitle_io::to_timeline(&p, rate(), &"x".repeat(124)).is_err());
    p.cues[0].text = format!("{}\n", vec!["x"; 64].join("\n"));
    assert!(subtitle_io::to_timeline(&p, rate(), "fresh").is_err());
}

#[test]
fn parser_caps_ignored_block_diagnostics_with_an_explicit_summary() {
    let input = format!(
        "WEBVTT\n\n{}00:00.000 --> 00:01.000\nx",
        "STYLE\nignored\n\n".repeat(10_000)
    );
    let parsed = subtitle_io::parse(input.as_bytes(), F::WebVtt).unwrap();
    assert_eq!(parsed.cues.len(), 1);
    assert!(parsed.warnings.len() <= 256);
    assert!(parsed.warnings.last().unwrap().contains("omitted"));
}

#[test]
fn conversion_preserves_parse_warnings_and_rejects_unbounded_public_warnings() {
    let mut parsed =
        subtitle_io::parse(b"1\n00:00:00,001 --> 00:00:00,002\n<b>x</b>", F::Srt).unwrap();
    let original = parsed.warnings.clone();
    let (_, warnings) = subtitle_io::to_timeline_with_warnings(&parsed, rate(), "fresh").unwrap();
    assert_eq!(&warnings[..original.len()], original);
    assert!(warnings.last().unwrap().contains("1 frame"));
    assert_eq!(parsed.warnings, original);
    parsed.warnings = vec!["x".into(); 257];
    assert!(subtitle_io::to_timeline_with_warnings(&parsed, rate(), "fresh").is_err());
}

#[test]
fn decoded_ass_like_payload_is_rejected_in_srt() {
    assert_entity_encoded_ass_rejected(F::Srt);
}

#[test]
fn decoded_ass_like_payload_is_rejected_in_webvtt() {
    assert_entity_encoded_ass_rejected(F::WebVtt);
}

fn assert_entity_encoded_ass_rejected(format: F) {
    for payload in [
        r"&#123;\an8}literal",
        r"&#x7B;\an8}literal",
        "{&#92;an8}literal",
        "{&#x5c;an8}literal",
        "&#123;&#92;an8}literal",
        "&#x7b;&#x5C;an8}literal",
    ] {
        let input = subtitle_payload(format, payload);
        let error = subtitle_io::parse(input.as_bytes(), format)
            .expect_err("decoded ASS-like text must be rejected consistently with encode");
        assert!(error.message.contains("ASS"), "{payload}: {error}");
        assert_eq!(error.cue, 1);
        assert!(error.line > 0);
    }
}

fn subtitle_payload(format: F, payload: &str) -> String {
    match format {
        F::Srt => format!("1\n00:00:00,000 --> 00:00:01,000\n{payload}"),
        F::WebVtt => format!("WEBVTT\n\n00:00.000 --> 00:01.000\n{payload}"),
    }
}

#[test]
fn ass_entity_guard_does_not_decode_literal_entities_twice() {
    for format in [F::Srt, F::WebVtt] {
        for (payload, expected) in [
            (r"&amp;#123;\an8}literal", r"&#123;\an8}literal"),
            ("{&amp;#92;an8}literal", "{&#92;an8}literal"),
            ("&amp;#123;&amp;#92;an8}literal", "&#123;&#92;an8}literal"),
        ] {
            let parsed =
                subtitle_io::parse(subtitle_payload(format, payload).as_bytes(), format).unwrap();
            assert_eq!(parsed.cues[0].text, expected);
            let cues = subtitle_io::to_timeline(&parsed, rate(), "fresh").unwrap();
            let encoded = subtitle_io::encode(&track(cues), rate(), format).unwrap();
            assert_eq!(
                subtitle_io::parse(&encoded, format).unwrap().cues[0].text,
                expected
            );
        }
    }
}

#[test]
fn oversized_entity_heavy_payload_is_rejected_without_unbounded_output() {
    let input = format!("1\n00:00:00,000 --> 00:00:01,000\n{}", "&".repeat(100_000));
    assert!(subtitle_io::parse(input.as_bytes(), F::Srt).is_err());
}
