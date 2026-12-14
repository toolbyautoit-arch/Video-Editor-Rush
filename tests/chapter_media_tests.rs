//! Native FFmetadata demuxer evidence, not a parser substitute or embedded-media claim.
use serde_json::Value;
use shotcut::{
    chapter_io,
    media::Toolchain,
    studio::Studio,
    timeline::{self, *},
};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const KNOWN_FFPROBE: &str = "C:/Users/admin/AppData/Local/Microsoft/WinGet/Packages/Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe/ffmpeg-9.0.1-full_build/bin/ffprobe.exe";
const OUTPUT_CAP: u64 = 1024 * 1024;
const STDERR_CAP: u64 = 64 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".agentteam/markers");
        fs::create_dir_all(&root).unwrap();
        loop {
            let path = root.join(format!(
                "integration-media-fixture-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create owned media fixture: {e}"),
            }
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> PathBuf {
        use std::io::Write;
        let path = self.path(name);
        File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        // Native FFprobe has no grandchildren. Always reap our own child, including unwind.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn capped_read(path: &Path, cap: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    File::open(path)
        .unwrap()
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(
        bytes.len() as u64 <= cap,
        "native capture exceeded {cap} bytes"
    );
    bytes
}
fn native(f: &Fixture, executable: &Path, args: &[&std::ffi::OsStr]) -> Vec<u8> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let out = f.path(&format!("capture-{id}.stdout"));
    let err = f.path(&format!("capture-{id}.stderr"));
    let stdout = File::options()
        .write(true)
        .create_new(true)
        .open(&out)
        .unwrap();
    let stderr = File::options()
        .write(true)
        .create_new(true)
        .open(&err)
        .unwrap();
    let mut child = ChildGuard(
        Command::new(executable)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr))
            .spawn()
            .unwrap_or_else(|e| panic!("UNQUALIFIED native tool {executable:?}: {e}")),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        assert!(
            fs::metadata(&out).unwrap().len() <= OUTPUT_CAP,
            "native stdout cap"
        );
        assert!(
            fs::metadata(&err).unwrap().len() <= STDERR_CAP,
            "native stderr cap"
        );
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "native FFprobe timed out after 10 seconds"
        );
        thread::sleep(Duration::from_millis(10));
    };
    let stdout = capped_read(&out, OUTPUT_CAP);
    let stderr = capped_read(&err, STDERR_CAP);
    assert!(
        status.success(),
        "native {args:?}: {status}; stderr={}",
        String::from_utf8_lossy(&stderr)
    );
    assert!(
        stderr.is_empty(),
        "native diagnostic: {}",
        String::from_utf8_lossy(&stderr)
    );
    stdout
}
fn ffprobe(f: &Fixture) -> PathBuf {
    // Explicit invalid overrides are errors, never a silent PATH fallback or skip.
    let path = if let Some(explicit) = std::env::var_os("FFPROBE_PATH") {
        let path = PathBuf::from(explicit);
        assert!(path.is_file(), "UNQUALIFIED FFPROBE_PATH {path:?}");
        path
    } else if Path::new(KNOWN_FFPROBE).is_file() {
        KNOWN_FFPROBE.into()
    } else {
        Toolchain::discover()
            .expect("UNQUALIFIED native FFprobe unavailable; no test skip")
            .ffprobe
    };
    let version = native(f, &path, &["-version".as_ref()]);
    let text = std::str::from_utf8(&version).unwrap();
    let line = text.lines().next().unwrap();
    assert_eq!(
        line.split_whitespace().nth(2).unwrap().split('-').next(),
        Some("9.0.1"),
        "UNQUALIFIED consumer version: update this explicitly version-bounded regression, do not assume future behavior"
    );
    eprintln!("NATIVE_CONSUMER path={path:?}; {line}");
    path
}
fn demux(f: &Fixture, probe: &Path, path: &Path) -> Vec<Value> {
    let output = native(
        f,
        probe,
        &[
            "-v".as_ref(),
            "error".as_ref(),
            "-f".as_ref(),
            "ffmetadata".as_ref(),
            "-show_chapters".as_ref(),
            "-of".as_ref(),
            "json".as_ref(),
            path.as_os_str(),
        ],
    );
    let json: Value = serde_json::from_slice(&output).expect("native FFprobe JSON");
    let chapters = json["chapters"]
        .as_array()
        .expect("native chapters array")
        .clone();
    eprintln!(
        "NATIVE_READBACK {} {}",
        path.file_name().unwrap().to_string_lossy(),
        serde_json::to_string(&chapters).unwrap()
    );
    chapters
}
fn assert_exact_time(chapter: &Value, field: &str, frame: i64, fps: Rate) {
    let value = &chapter[field];
    let tick = value
        .as_i64()
        .unwrap_or_else(|| value.as_str().unwrap().parse().unwrap());
    let (num, den) = chapter["time_base"]
        .as_str()
        .unwrap()
        .split_once('/')
        .unwrap();
    let num: i128 = num.parse().unwrap();
    let den: i128 = den.parse().unwrap();
    assert!(tick >= 0 && num > 0 && den > 0);
    // tick * consumer_timebase == frame * inverse FPS, even if rescaled.
    assert_eq!(
        i128::from(tick) * num * i128::from(fps.num),
        i128::from(frame) * i128::from(fps.den) * den,
        "{field} exact rational: {chapter}"
    );
}
fn project(rate: Rate) -> Project {
    let mut p = Project::default();
    p.profile.frame_rate = rate;
    let id = AssetId::new("unrelated-source").unwrap();
    p.assets.insert(
        id.clone(),
        Asset {
            path: "source.mp4".into(),
            duration: Frame(150),
            duration_rate: rate,
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: rate,
                time_base: Rate::new(1, 90000).unwrap(),
                start_pts: 0,
            }),
            audio: None,
            still_image: false,
        },
    );
    p.tracks[0].clips.push(Clip {
        id: "clip".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(80),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(80)),
    });
    p.subtitle_tracks.push(SubtitleTrack {
        id: "subs".into(),
        name: "字幕".into(),
        hidden: false,
        locked: false,
        cues: vec![SubtitleCue {
            id: "tail".into(),
            start: Frame(75),
            end: Frame(211),
            text: "subtitle extends duration".into(),
            style: TextStyle::default(),
        }],
    });
    // Deliberately unsorted. First nonzero marker leaves the intro unchaptered.
    p.markers = vec![
        Marker {
            at: Frame(89),
            label: "last 雪 😀 =;#".into(),
        },
        Marker {
            at: Frame(7),
            label: r"interior\path café =;#".into(),
        },
        Marker {
            at: Frame(37),
            label: r"literal\ntext 日本語 =;#".into(),
        },
    ];
    p.notes = "Unrelated notes preserved during sidecar export".into();
    timeline::validate(&p).unwrap();
    assert_eq!(p.duration().unwrap(), Frame(211));
    p
}
fn assert_product_chapters(chapters: &[Value], rate: Rate) {
    let expected = [
        (7, 37, r"interior\path café =;#"),
        (37, 89, r"literal\ntext 日本語 =;#"),
        (89, 211, "last 雪 😀 =;#"),
    ];
    assert_eq!(
        chapters.len(),
        expected.len(),
        "no synthetic intro or lost chapter"
    );
    for (chapter, (start, end, title)) in chapters.iter().zip(expected) {
        assert_eq!(chapter["tags"]["title"].as_str(), Some(title));
        assert_exact_time(chapter, "start", start, rate);
        assert_exact_time(chapter, "end", end, rate);
    }
}
fn finish_export(studio: &mut Studio) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while studio.chapters_exporting() {
        studio.poll();
        assert!(
            Instant::now() < deadline,
            "Studio background export timeout: {}",
            studio.status
        );
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!studio.status.starts_with("Error:"), "{}", studio.status);
}

#[test]
fn ffmetadata_demuxer_exact_chapters_after_encode_and_no_tools_studio_export_four_rates() {
    let f = Fixture::new();
    let probe = ffprobe(&f);
    f.write_new("source.mp4", b"unrelated source sentinel\0");
    for (num, den) in [(25, 1), (24000, 1001), (30000, 1001), (60000, 1001)] {
        let rate = Rate::new(num, den).unwrap();
        let p = project(rate);
        let before = p.clone();
        let bytes = chapter_io::encode(&p).unwrap();
        assert_eq!(p, before, "encoding cannot sort canonical marker vector");
        assert!(bytes.starts_with(b";FFMETADATA1\n"));
        assert!(!bytes.starts_with(&[0xef, 0xbb, 0xbf]));
        assert!(!bytes.contains(&b'\r'));
        assert!(bytes.ends_with(b"\n") && !bytes.ends_with(b"\n\n"));
        let direct = f.write_new(&format!("encoded-{num}-{den}.ffmetadata"), &bytes);
        assert_product_chapters(&demux(&f, &probe, &direct), rate);

        let document = f.path(&format!("project-{num}-{den}.json"));
        shotcut::document_io::save_new(&document, &p).unwrap();
        let document_bytes = fs::read(&document).unwrap();
        let published = f.path(&format!("published-{num}-{den}.ffmetadata"));
        let mut studio = Studio::new(None, f.0.clone());
        // Public observation fields are populated as in existing public Studio integrations.
        studio.project = p.clone();
        studio.document_path = Some(document.clone());
        let stamp = studio.gesture_stamp();
        let dirty = studio.dirty;
        let history = (studio.can_undo(), studio.can_redo());
        let jobs = studio.jobs.clone();
        assert!(
            studio.can_export_chapters(),
            "sidecar export requires no Toolchain"
        );
        studio.export_chapters(published.clone());
        assert!(
            studio.chapters_exporting(),
            "accepted request has public pending state"
        );
        finish_export(&mut studio);
        assert!(published.is_file(), "publication failed: {}", studio.status);
        assert_eq!(
            fs::read(&published).unwrap(),
            bytes,
            "publisher consumes codec verbatim"
        );
        assert_product_chapters(&demux(&f, &probe, &published), rate);
        assert_eq!(studio.project, before);
        assert_eq!(studio.dirty, dirty);
        assert_eq!((studio.can_undo(), studio.can_redo()), history);
        assert_eq!(studio.gesture_stamp(), stamp);
        assert_eq!(studio.jobs, jobs, "sidecar is not a video job");
        assert_eq!(studio.document_path.as_ref(), Some(&document));
        assert_eq!(fs::read(&document).unwrap(), document_bytes);
        assert_eq!(
            fs::read(f.path("source.mp4")).unwrap(),
            b"unrelated source sentinel\0"
        );
        assert!(studio.can_export_chapters());
    }
}

#[test]
fn terminal_backslash_encoder_rejection_is_export_only_and_does_not_normalize_domain() {
    let mut p = project(Rate::new(30000, 1001).unwrap());
    for index in [1, 0] {
        // earliest and final chronological positions
        let before = p.clone();
        p.markers[index].label = "terminal\\".into();
        timeline::validate(&p).unwrap();
        let invalid = p.clone();
        assert!(
            chapter_io::encode(&p).is_err(),
            "LF-terminated policy must reject terminal literal backslash"
        );
        assert_eq!(p, invalid, "rejected export cannot rewrite marker label");
        p = before;
    }
}

#[test]
fn native_ffprobe_9_0_1_terminal_backslash_lf_vs_eof_and_interior_controls() {
    let f = Fixture::new();
    let probe = ffprobe(&f);
    // Independent raw bytes: do NOT use the product encoder for these research inputs.
    let first = ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=0\nEND=30\ntitle=";
    let second = "\n[CHAPTER]\nTIMEBASE=1001/30000\nSTART=30\nEND=60\ntitle=";
    let cases = [
        (
            "first-terminal-lf",
            format!("{first}first\\\\{second}second normal\n"),
            vec!["second normal"],
        ),
        (
            "last-terminal-lf",
            format!("{first}first normal{second}last\\\\\n"),
            vec!["first normal", "last\\\n"],
        ),
        (
            "last-terminal-eof",
            format!("{first}first normal{second}last\\\\"),
            vec!["first normal", "last\\"],
        ),
        (
            "controls-lf",
            format!("{first}control\\\\inside{second}literal\\\\ntext\n"),
            vec![r"control\inside", r"literal\ntext"],
        ),
    ];
    let rate = Rate::new(30000, 1001).unwrap();
    for (name, raw, expected_titles) in cases {
        assert_eq!(raw.matches("[CHAPTER]").count(), 2);
        assert!(!raw.contains('\r'));
        let path = f.write_new(&format!("{name}.ffmetadata"), raw.as_bytes());
        let chapters = demux(&f, &probe, &path);
        assert_eq!(
            chapters.len(),
            expected_titles.len(),
            "pinned 9.0.1 count for {name}"
        );
        for (index, (chapter, title)) in chapters.iter().zip(expected_titles).enumerate() {
            assert_eq!(
                chapter["tags"]["title"].as_str(),
                Some(title),
                "pinned 9.0.1 title for {name}"
            );
            assert_exact_time(chapter, "start", index as i64 * 30, rate);
            assert_exact_time(chapter, "end", (index as i64 + 1) * 30, rate);
        }
    }
}
