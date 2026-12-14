use shotcut::{document_io, mlt::export_file, studio::Studio, timeline::*};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
};
struct Fixture {
    dir: PathBuf,
    input: PathBuf,
    output: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn fixture(case: &str) -> Fixture {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let dir = target.join(format!("mlt-file-{}-{case}", process::id()));
    fs::create_dir(&dir).unwrap();
    let files = Fixture {
        input: dir.join("input.json"),
        output: dir.join("output.mlt"),
        dir,
    };
    fs::write(files.dir.join("av.mp4"), b"dummy media").unwrap();
    let mut studio = Studio::new(None, files.dir.clone());
    let project = &mut studio.project;
    let id = AssetId::new("media").unwrap();
    let rate = project.profile.frame_rate;
    project.assets.insert(
        id.clone(),
        Asset {
            path: "av.mp4".into(),
            duration: Frame(300),
            duration_rate: rate,
            video: Some(VideoInfo {
                stream_index: 0,
                width: 1280,
                height: 720,
                frame_rate: rate,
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
    project.tracks[0].clips.push(Clip {
        id: "source".into(),
        asset_id: id,
        start: Frame(0),
        in_frame: SourceFrame::integer(5),
        out_frame: SourceFrame::integer(35),
        speed: Rate::new(1, 1).unwrap(),
        effects: Effects::neutral(Frame(30)),
    });
    document_io::save_new(&files.input, project).unwrap();
    files
}
fn assert_export(path: &Path) {
    let xml = fs::read_to_string(path).unwrap();
    assert!(xml.contains("<mlt "));
    assert!(xml.contains(r#"<property name="resource">av.mp4</property>"#));
    assert!(xml.contains(r#"<entry producer="producer0" in="5" out="34"/>"#));
    assert!(xml.contains(r#"<track producer="playlist0"/>"#));
    assert!(xml.trim_end().ends_with("</mlt>"));
}
#[test]
fn exports_schema_2_project_as_mlt() {
    let files = fixture("success");
    export_file(&files.input, &files.output).unwrap();
    assert_export(&files.output);
}

fn poll_while(studio: &mut Studio, pending: &str) {
    use std::time::{Duration, Instant};

    assert_eq!(studio.status, pending);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        studio.poll();
        if studio.status != pending {
            return;
        }
        assert!(Instant::now() < deadline, "Timed out: {pending}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn export_from_studio(files: &Fixture) -> String {
    let input = fs::read(&files.input).unwrap();
    let mut studio = Studio::new(None, files.dir.clone());
    studio.open(files.input.clone());
    poll_while(&mut studio, "Opening project");
    assert_eq!(studio.status, "Project opened");
    let saved = studio.project.clone();
    let document_path = studio.document_path.clone().unwrap();
    let base_dir = studio.base_dir.clone();

    // Leave an unsaved gap on the timeline and an edit on each history stack.
    for start in [12, 24] {
        studio.edit(Edit::Move {
            clip: "source".into(),
            track: studio.selected_track.clone(),
            start: Frame(start),
        });
    }
    studio.undo();
    assert!(studio.dirty && studio.can_undo() && studio.can_redo());
    let edited = studio.project.clone();

    studio.export_mlt(files.output.clone());
    assert!(!studio.saving);
    poll_while(&mut studio, "Exporting MLT project");
    let status = studio.status.clone();
    assert_eq!(studio.project, edited);
    assert!(studio.dirty && !studio.saving);
    assert_eq!(studio.document_path.as_ref(), Some(&document_path));
    assert_eq!(studio.base_dir, base_dir);
    assert_eq!(fs::read(&files.input).unwrap(), input);

    studio.redo();
    assert_eq!(studio.project.tracks[0].clips[0].start, Frame(24));
    studio.undo();
    assert_eq!(studio.project, edited);
    studio.undo();
    assert_eq!(studio.project, saved);
    assert!(!studio.dirty && !studio.can_undo());
    status
}

#[test]
fn studio_exports_unsaved_edits_as_mlt() {
    let files = fixture("studio-success");
    let status = export_from_studio(&files);
    assert_eq!(
        status,
        format!("Exported MLT project {}", files.output.display())
    );
    assert_export(&files.output);
    let xml = fs::read_to_string(&files.output).unwrap();
    assert!(xml.contains(r#"<blank length="12"/>"#));
}

#[test]
fn studio_refuses_to_overwrite_existing_mlt() {
    let files = fixture("studio-existing");
    fs::write(&files.output, b"original").unwrap();
    let status = export_from_studio(&files);
    assert!(
        status.starts_with("Error exporting MLT project:"),
        "{status}"
    );
    assert_eq!(fs::read(&files.output).unwrap(), b"original");
}

#[test]
fn refuses_missing_media_without_creating_output() {
    let files = fixture("missing");
    fs::remove_file(files.dir.join("av.mp4")).unwrap();
    assert!(export_file(&files.input, &files.output).is_err());
    assert!(!files.output.exists());
}
#[test]
fn refuses_output_in_a_different_directory() {
    let files = fixture("directory");
    let other = files.dir.join("other");
    fs::create_dir(&other).unwrap();
    let output = other.join("output.mlt");
    assert!(export_file(&files.input, &output).is_err());
    assert!(!output.exists());
}
#[test]
fn preserves_existing_output() {
    let files = fixture("existing");
    fs::write(&files.output, b"original").unwrap();
    assert!(export_file(&files.input, &files.output).is_err());
    assert_eq!(fs::read(&files.output).unwrap(), b"original");
}
#[test]
fn cli_exports_relative_input_and_output() {
    let files = fixture("cli");
    let result = Command::new(env!("CARGO_BIN_EXE_shotcut-mlt"))
        .current_dir(&files.dir)
        .args(["input.json", "output.mlt"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_export(&files.output);
}
