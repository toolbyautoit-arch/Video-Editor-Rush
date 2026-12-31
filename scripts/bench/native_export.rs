//! Standalone benchmark for a native 30 fps MP4, linked against a release build.
//! See scripts/bench/README.md for setup and validation.
use shotcut::{
    media::{self, CancelToken, Toolchain},
    render::timeline::{EncodingBackend, ExportQuality, ExportResolution, ExportSettings},
    studio::{JobState, Selection, Studio},
    timeline::{AssetId, Clip, Edit, Effects, Frame, Project, Rate, SourceFrame},
};
use std::{
    env,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() {
    let mut args = env::args_os().skip(1);
    let input = std::path::absolute(args.next().expect("input MP4")).unwrap();
    let mode = args.next().unwrap().into_string().unwrap();
    let root = input.parent().unwrap().to_path_buf();
    let tools = Toolchain::discover().unwrap();
    let mut asset = media::probe_asset(&input, &tools, &CancelToken::default()).unwrap();
    let video = asset.video.as_ref().unwrap();
    let fps = Rate::new(30, 1).unwrap();
    assert_eq!(video.frame_rate, fps);
    assert_eq!(asset.duration_rate, fps);
    assert_eq!(asset.duration.0, 3600);
    let native = (video.width, video.height);
    asset.path = input.file_name().unwrap().into();
    let mut project = Project::default();
    project.profile.frame_rate = fps;
    let id = AssetId::new("source").unwrap();
    project.assets.insert(id.clone(), asset);
    for i in 0..20 {
        let k = if mode == "reorder" { i * 7 % 20 } else { i };
        project.tracks[0].clips.push(Clip {
            id: format!("cut{i}"),
            asset_id: id.clone(),
            start: Frame(i * 180),
            in_frame: SourceFrame::integer(k * 180),
            out_frame: SourceFrame::integer(k * 180 + 180),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(180)),
        });
    }
    let mut studio = Studio::new(Some(tools), root);
    studio.project = project;
    if mode == "cut-move" {
        // Remove the middle third of cut3. Move the following two complete
        // segments to the occupied origin and check the retained duration.
        studio.enable_preroll();
        let track = studio.project.tracks[0].id.clone();
        let selection = |clip: &str| Selection {
            track: track.clone(),
            clip: clip.into(),
        };
        studio.select(Some(selection("cut3")));
        studio.seek_preview(600);
        studio.split_selected();
        let middle = studio.project.tracks[0].clips[4].id.clone();
        studio.select(Some(selection(&middle)));
        studio.seek_preview(660);
        studio.split_selected();
        studio.delete_selected(true);
        assert_eq!(studio.playhead, 600);
        assert_eq!(studio.project.tracks[0].clips[4].start, Frame(600));
        let before_move = studio.project.clone();
        studio.select(Some(selection("cut4")));
        studio.select_range(selection("cut5"));
        studio.edit(Edit::MoveClips {
            track: track.clone(),
            destination: track,
            clips: vec!["cut4".into(), "cut5".into()],
            start: Frame(0),
        });
        assert_eq!(studio.project.find_clip("cut4").unwrap().1.start, Frame(0));
        assert_eq!(
            studio.project.find_clip("cut5").unwrap().1.start,
            Frame(180)
        );
        assert_eq!(studio.project.duration().unwrap(), Frame(3540));
        let edited = studio.project.clone();
        studio.undo();
        assert_eq!(studio.project, before_move);
        studio.redo();
        assert_eq!(studio.project, edited);
    }
    if mode == "monitor" {
        studio.enable_preroll();
        for target in [
            0, 900, 2700, 1800, 3510, 300, 1801, 1802, 1803, 1804, 900, 2700,
        ] {
            let rev = studio.preview_revision;
            let t = Instant::now();
            studio.seek(target);
            loop {
                studio.poll();
                if studio.preview_revision != rev && studio.preview.is_some() {
                    break;
                }
                assert!(t.elapsed() < Duration::from_secs(60), "{}", studio.status);
                thread::sleep(Duration::from_millis(1));
            }
            let img = studio.preview.as_ref().unwrap();
            println!(
                "target={target} ms={:.3} size={}x{}",
                t.elapsed().as_secs_f64() * 1000.,
                img.width,
                img.height
            );
        }
        return;
    }
    let quality = match mode.as_str() {
        "high" => ExportQuality::High,
        "lossless" | "reorder" | "cut-move" => ExportQuality::Lossless,
        _ => panic!("expected monitor, high, lossless, reorder or cut-move"),
    };
    let destination = PathBuf::from(args.next().expect("new output path"));
    assert!(destination.is_absolute());
    let settings = ExportSettings {
        backend: EncodingBackend::Nvenc,
        quality,
        ..Default::default()
    };
    let t = Instant::now();
    studio.export_with_resolution(destination, settings, ExportResolution::Source(id));
    while studio.exporting {
        studio.poll();
        assert!(t.elapsed() < Duration::from_secs(600));
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        studio
            .jobs
            .last()
            .is_some_and(|j| j.state == JobState::Completed),
        "{}",
        studio.status
    );
    println!(
        "native={}x{} export_s={:.6}",
        native.0,
        native.1,
        t.elapsed().as_secs_f64()
    );
}
