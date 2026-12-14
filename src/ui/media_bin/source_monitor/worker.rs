//! Transient source still decoder. No project preview state enters this module.
use crate::{
    media::{CancelToken, Toolchain},
    render::{self, PreviewFrame},
    timeline::{
        Asset, AssetId, Clip, Effects, Frame, Profile, Project, Rate, SourceFrame, Track, TrackKind,
    },
};
use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::ui) struct Identity {
    pub stamp: (u64, u64),
    pub base: PathBuf,
    pub profile: Profile,
    pub asset_id: AssetId,
    pub asset: Asset,
    pub request: u64,
    pub cursor: i64,
}
pub(in crate::ui) struct Reply {
    pub identity: Identity,
    pub result: Result<PreviewFrame, String>,
}
struct Job {
    identity: Identity,
    cancel: CancelToken,
}
#[derive(Default)]
struct Slot {
    pending: Option<Job>,
    active: Option<CancelToken>,
    completed: Option<Reply>,
    stop: bool,
}
/// Slot replacement is bounded: exactly one active, pending and completed value.
pub(in crate::ui) struct Worker {
    slot: Arc<(Mutex<Slot>, Condvar)>,
}
impl Worker {
    pub fn new(tools: Toolchain) -> Self {
        Self::start(move |identity, cancel| decode(identity, &tools, cancel))
    }
    fn start(
        decode: impl Fn(&Identity, &CancelToken) -> Result<PreviewFrame, String> + Send + 'static,
    ) -> Self {
        let slot = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let worker = slot.clone();
        thread::Builder::new()
            .name("source-still".into())
            .spawn(move || {
                loop {
                    let job = {
                        let mut state = worker.0.lock().unwrap();
                        while state.pending.is_none() && !state.stop {
                            state = worker.1.wait(state).unwrap();
                        }
                        if state.stop {
                            break;
                        }
                        let job = state.pending.take().unwrap();
                        state.active = Some(job.cancel.clone());
                        job
                    };
                    let result = decode(&job.identity, &job.cancel);
                    let mut state = worker.0.lock().unwrap();
                    state.active = None;
                    if !state.stop && !job.cancel.is_cancelled() && state.pending.is_none() {
                        state.completed = Some(Reply {
                            identity: job.identity,
                            result,
                        });
                    }
                }
            })
            .expect("start source still worker");
        Self { slot }
    }
    pub fn submit(&self, identity: Identity) {
        let mut state = self.slot.0.lock().unwrap();
        if let Some(active) = &state.active {
            active.cancel();
        }
        if let Some(pending) = state.pending.take() {
            pending.cancel.cancel();
        }
        state.completed = None;
        state.pending = Some(Job {
            identity,
            cancel: CancelToken::default(),
        });
        self.slot.1.notify_one();
    }
    pub fn invalidate(&self) {
        let mut state = self.slot.0.lock().unwrap();
        if let Some(active) = &state.active {
            active.cancel();
        }
        if let Some(pending) = state.pending.take() {
            pending.cancel.cancel();
        }
        state.completed = None;
    }
    pub fn take(&self) -> Option<Reply> {
        self.slot.0.lock().unwrap().completed.take()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.invalidate();
        self.slot.0.lock().unwrap().stop = true;
        self.slot.1.notify_one();
    }
}
fn projection(identity: &Identity) -> Result<Project, String> {
    let duration = identity
        .asset
        .duration_at(identity.profile.frame_rate)
        .map_err(|e| e.to_string())?;
    if identity.cursor < 0 || identity.cursor >= duration.0 {
        return Err("source cursor outside asset".into());
    }
    if identity.asset.video.is_none() {
        return Err("Audio-only source: no still image".into());
    }
    let mut project = Project {
        profile: Profile {
            width: 320,
            height: 180,
            ..identity.profile.clone()
        },
        ..Project::default()
    };
    project
        .assets
        .insert(identity.asset_id.clone(), identity.asset.clone());
    let mut track = Track::new("source-monitor", "Source", TrackKind::Video);
    track.muted = true;
    track.clips.push(Clip {
        id: "source-monitor-clip".into(),
        asset_id: identity.asset_id.clone(),
        start: Frame(0),
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(duration.0),
        speed: Rate { num: 1, den: 1 },
        effects: Effects::neutral(duration),
    });
    project.tracks = vec![track];
    Ok(project)
}
fn decode(
    identity: &Identity,
    tools: &Toolchain,
    cancel: &CancelToken,
) -> Result<PreviewFrame, String> {
    if cancel.is_cancelled() {
        return Err("source decode cancelled".into());
    }
    let project = projection(identity)?;
    let plan = render::timeline::compile(&project, &identity.base).map_err(|e| e.to_string())?;
    if cancel.is_cancelled() {
        return Err("source decode cancelled".into());
    }
    render::timeline::preview(&plan, tools, Frame(identity.cursor), cancel)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    fn identity(request: u64) -> Identity {
        Identity {
            stamp: (1, 2),
            base: "workspace".into(),
            profile: Profile::default(),
            asset_id: AssetId::new("a").unwrap(),
            asset: Asset {
                path: "test.mp4".into(),
                duration: Frame(300),
                duration_rate: Rate { num: 30, den: 1 },
                video: None,
                audio: None,
                still_image: false,
            },
            request,
            cursor: 0,
        }
    }
    struct PaintEditor {
        monitor: super::super::SourceMonitorState,
        studio: crate::studio::Studio,
        id: AssetId,
        ctx: eframe::egui::Context,
        time: f64,
    }
    impl PaintEditor {
        fn new() -> Self {
            let mut studio = crate::studio::Studio::new(None, "paint-test-base".into());
            let id = AssetId::new("source-1").unwrap();
            let mut asset = identity(0).asset;
            asset.video = Some(crate::timeline::VideoInfo {
                stream_index: 0,
                width: 640,
                height: 360,
                frame_rate: Rate { num: 30, den: 1 },
                time_base: Rate { num: 1, den: 30 },
                start_pts: 0,
            });
            studio.project.assets.insert(id.clone(), asset);
            let ctx = eframe::egui::Context::default();
            let mut monitor = super::super::SourceMonitorState::new(Some(Toolchain {
                ffmpeg: "unused".into(),
                ffprobe: "unused".into(),
            }));
            monitor.worker = Some(Worker {
                slot: Arc::new((Mutex::new(Slot::default()), Condvar::new())),
            });
            monitor.sync(&studio, Some(&id), &ctx);
            Self {
                monitor,
                studio,
                id,
                ctx,
                time: 0.0,
            }
        }
        fn frame(&mut self, events: Vec<eframe::egui::Event>) -> eframe::egui::FullOutput {
            use eframe::egui;
            self.time += 0.02;
            self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(350.0, 700.0),
                    )),
                    time: Some(self.time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        self.monitor.show(ui, &mut self.studio, &self.id, true)
                    });
                },
            )
        }
        fn accept_image(&mut self) -> eframe::egui::TextureId {
            let identity = self.monitor.desired.clone().unwrap();
            self.monitor
                .worker
                .as_ref()
                .unwrap()
                .slot
                .0
                .lock()
                .unwrap()
                .completed = Some(Reply {
                identity,
                result: Ok(PreviewFrame {
                    width: 2,
                    height: 2,
                    rgba: [255, 0, 0, 255].repeat(4),
                }),
            });
            self.monitor.sync(&self.studio, Some(&self.id), &self.ctx);
            self.monitor.texture.as_ref().unwrap().id()
        }
    }
    fn emitted_image(output: &eframe::egui::FullOutput, texture: eframe::egui::TextureId) -> bool {
        use eframe::egui::Shape;
        fn has(shape: &Shape, texture: eframe::egui::TextureId) -> bool {
            match shape {
                Shape::Mesh(mesh) => mesh.texture_id == texture,
                Shape::Rect(rect) => rect.fill_texture_id() == texture,
                Shape::Vec(shapes) => shapes.iter().any(|shape| has(shape, texture)),
                _ => false,
            }
        }
        output.shapes.iter().any(|shape| has(&shape.shape, texture))
    }
    fn label(output: &eframe::egui::FullOutput, value: &str) -> eframe::egui::Rect {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                eframe::egui::Shape::Text(text) if text.galley.text() == value => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("actual rendered {value} control"))
    }
    fn button(pos: eframe::egui::Pos2, pressed: bool) -> eframe::egui::Event {
        eframe::egui::Event::PointerButton {
            pos,
            button: eframe::egui::PointerButton::Primary,
            pressed,
            modifiers: eframe::egui::Modifiers::NONE,
        }
    }
    #[test]
    fn cursor_raw_input_must_not_emit_previous_source_texture_in_changed_frame() {
        use eframe::egui;
        let mut editor = PaintEditor::new();
        let old = editor.accept_image();
        let first = editor.frame(vec![]);
        assert!(
            emitted_image(&first, old),
            "test begins with accepted displayed source pixels"
        );
        let cursor = label(&first, "Cursor");
        let pos = egui::pos2(cursor.right() + 30.0, cursor.center().y);
        editor.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
        editor.frame(vec![button(pos, false)]);
        let changed = editor.frame(vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Text("2".into()),
        ]);
        assert_eq!(
            editor.monitor.cursor, "2",
            "actual TextEdit consumed keyboard input"
        );
        assert!(
            !emitted_image(&changed, old),
            "old source texture must be absent from the SAME cursor-change FullOutput, not only cleared after painting"
        );
        assert!(editor.monitor.texture.is_none());
        assert_eq!(editor.monitor.desired.as_ref().unwrap().cursor, 2);
    }
    #[test]
    fn apply_reset_clicks_must_not_emit_previous_source_texture_in_changed_frame() {
        use eframe::egui;
        for control in ["Apply range", "Reset range"] {
            let mut editor = PaintEditor::new();
            if control == "Reset range" {
                editor.studio.set_source_range(
                    editor.id.clone(),
                    Some(crate::timeline::SourceRange {
                        in_frame: SourceFrame::integer(0),
                        out_frame: SourceFrame::integer(20),
                    }),
                );
                editor
                    .monitor
                    .sync(&editor.studio, Some(&editor.id), &editor.ctx);
            } else {
                editor.monitor.out_bound = "20".into();
            }
            let before = editor.studio.project.clone();
            let old = editor.accept_image();
            let first = editor.frame(vec![]);
            assert!(emitted_image(&first, old));
            let pos = label(&first, control).center();
            editor.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
            let changed = editor.frame(vec![button(pos, false)]);
            assert_ne!(
                editor.studio.project, before,
                "actual {control} click edits canonical range"
            );
            assert!(
                !emitted_image(&changed, old),
                "old texture emitted on actual {control} change frame"
            );
            editor.studio.undo();
            assert_eq!(editor.studio.project, before, "one undo restores {control}");
        }
    }
    #[test]
    fn source_change_clears_emitted_pixels_but_set_in_out_do_not_resubmit_decode() {
        use eframe::egui;
        let mut editor = PaintEditor::new();
        let old = editor.accept_image();
        let request = editor.monitor.desired.as_ref().unwrap().request;
        let mut output = editor.frame(vec![]);
        for control in ["Set In", "Set Out"] {
            let before = editor.studio.project.clone();
            let pos = label(&output, control).center();
            editor.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
            output = editor.frame(vec![button(pos, false)]);
            assert!(
                emitted_image(&output, old),
                "draft-only {control} keeps matching source image"
            );
            assert_eq!(
                editor.monitor.desired.as_ref().unwrap().request,
                request,
                "draft-only buttons do not submit spurious decodes"
            );
            assert_eq!(editor.studio.project, before);
        }
        editor
            .studio
            .project
            .assets
            .get_mut(&editor.id)
            .unwrap()
            .path = "other-source.mp4".into();
        let changed = editor.frame(vec![]);
        assert!(!emitted_image(&changed, old));
        assert!(editor.monitor.desired.as_ref().unwrap().request > request);
    }
    #[test]
    fn replacement_cancels_active_and_keeps_only_latest_pending() {
        let (entered, observed) = mpsc::sync_channel(2);
        let (release, gate) = mpsc::sync_channel(1);
        let worker = Worker::start(move |id, cancel| {
            entered.send((id.request, cancel.clone())).unwrap();
            if id.request == 1 {
                gate.recv_timeout(Duration::from_secs(3)).unwrap();
            }
            Err("test decode complete".into())
        });
        worker.submit(identity(1));
        let (_, active) = observed.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.submit(identity(2));
        worker.submit(identity(3));
        let cancelled = active.is_cancelled();
        assert_eq!(
            worker
                .slot
                .0
                .lock()
                .unwrap()
                .pending
                .as_ref()
                .unwrap()
                .identity
                .request,
            3
        );
        release.send(()).unwrap();
        assert!(
            cancelled,
            "replacing a seek must cancel the actual active token"
        );
        assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap().0, 3);
    }
    #[test]
    fn drop_signals_cancel_without_waiting_for_decoder_reap() {
        let (entered, observed) = mpsc::sync_channel(1);
        let (release, gate) = mpsc::sync_channel(1);
        let (exited, exit) = mpsc::sync_channel(1);
        let worker = Worker::start(move |_, cancel| {
            entered.send(cancel.clone()).unwrap();
            gate.recv_timeout(Duration::from_secs(3)).unwrap();
            exited.send(()).unwrap();
            Err("cancelled".into())
        });
        worker.submit(identity(1));
        let token = observed.recv_timeout(Duration::from_secs(2)).unwrap();
        let start = Instant::now();
        drop(worker);
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(token.is_cancelled());
        release.send(()).unwrap();
        exit.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    /// Private media generated for each invocation; never reads or replaces parent/native fixtures.
    struct ColorFixture(PathBuf);
    impl ColorFixture {
        fn new(tools: &Toolchain) -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
            let base = loop {
                let candidate = root.join(format!(
                    "source-monitor-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                if candidate.exists() {
                    continue;
                }
                assert!(
                    !candidate.exists(),
                    "fixture starts absent, including on a fresh checkout"
                );
                match std::fs::create_dir(&candidate) {
                    Ok(()) => break candidate,
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create private source fixture: {error}"),
                }
            };
            let fixture = Self(base);
            fixture.encode(
                tools,
                "segments.mp4",
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=640x360:r=30:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=640x360:r=30:d=1",
                    "-filter_complex",
                    "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                    "-map",
                    "[v]",
                    "-frames:v",
                    "60",
                ],
            );
            fixture.encode(
                tools,
                "green.mp4",
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=green:s=640x360:r=30:d=3",
                    "-frames:v",
                    "90",
                ],
            );
            eprintln!(
                "SELF-CONTAINED source fixture generated: {}",
                fixture.0.display()
            );
            fixture
        }
        fn encode(&self, tools: &Toolchain, name: &str, inputs: &[&str]) {
            let destination = self.0.join(name);
            assert!(!destination.exists(), "fixture output must start absent");
            let mut args: Vec<std::ffi::OsString> = [
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-n",
                "-filter_complex_threads",
                "1",
            ]
            .into_iter()
            .map(Into::into)
            .collect();
            args.extend(inputs.iter().map(std::ffi::OsString::from));
            args.extend(
                [
                    "-an",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-crf",
                    "18",
                    "-pix_fmt",
                    "yuv420p",
                    "-threads",
                    "1",
                ]
                .into_iter()
                .map(std::ffi::OsString::from),
            );
            args.push(destination.into_os_string());
            let job = crate::media::JobSpec {
                executable: tools.ffmpeg.clone(),
                args,
            };
            bounded_media("finite fixture encode", |cancel| {
                crate::media::run(&job, cancel).map_err(|e| e.to_string())
            });
        }
        fn project(&self, tools: &Toolchain) -> Project {
            let mut project = Project {
                profile: Profile {
                    width: 640,
                    height: 360,
                    ..Profile::default()
                },
                ..Project::default()
            };
            for (name, duration) in [("segments", 60), ("green", 90)] {
                let filename = format!("{name}.mp4");
                let mut asset = bounded_media("fixture probe", |cancel| {
                    crate::media::probe_asset(&self.0.join(&filename), tools, cancel)
                        .map_err(|e| e.to_string())
                });
                assert_eq!(
                    asset.duration_at(project.profile.frame_rate).unwrap(),
                    Frame(duration)
                );
                let video = asset.video.as_ref().expect("probed video source");
                assert_eq!(
                    (video.width, video.height, video.frame_rate),
                    (640, 360, Rate { num: 30, den: 1 })
                );
                asset.path = filename.into();
                project.assets.insert(AssetId::new(name).unwrap(), asset);
            }
            project.tracks[0].clips.push(Clip {
                id: "green-background".into(),
                asset_id: AssetId::new("green").unwrap(),
                start: Frame(0),
                in_frame: SourceFrame::integer(0),
                out_frame: SourceFrame::integer(90),
                speed: Rate { num: 1, den: 1 },
                effects: Effects::neutral(Frame(90)),
            });
            assert!(
                project
                    .tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .all(|clip| clip.asset_id.as_str() != "segments"),
                "red/blue source remains unplaced"
            );
            crate::timeline::validate(&project).unwrap();
            project
        }
    }
    impl Drop for ColorFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0)
                .expect("remove only this invocation's private source fixture");
        }
    }
    fn bounded_media<T>(
        label: &str,
        operation: impl FnOnce(&CancelToken) -> Result<T, String>,
    ) -> T {
        let cancel = CancelToken::default();
        let timeout_cancel = cancel.clone();
        let (done, wait) = mpsc::sync_channel::<()>(1);
        let watchdog = thread::spawn(move || {
            if wait.recv_timeout(Duration::from_secs(12)).is_err() {
                timeout_cancel.cancel();
            }
        });
        let result = operation(&cancel);
        let _ = done.send(());
        watchdog.join().unwrap();
        assert!(
            !cancel.is_cancelled(),
            "{label} exceeded 12s cancellation deadline"
        );
        result.unwrap_or_else(|error| panic!("{label}: {error}"))
    }
    #[test]
    fn real_ffmpeg_worker_source_cursor_is_red_then_blue_not_project_green() {
        let tools = Toolchain::discover()
            .expect("configured FFmpeg and ffprobe required for source monitor integration test");
        let fixture = ColorFixture::new(&tools);
        let base = fixture.0.clone();
        let project = fixture.project(&tools);
        let id = AssetId::new("segments").unwrap();
        let worker = Worker::new(tools.clone());
        for (request, cursor, channel) in [(1, 0, 0), (2, 40, 2)] {
            let desired = Identity {
                stamp: (1, 1),
                base: base.clone(),
                profile: project.profile.clone(),
                asset_id: id.clone(),
                asset: project.assets[&id].clone(),
                request,
                cursor,
            };
            worker.submit(desired.clone());
            let deadline = Instant::now() + Duration::from_secs(12);
            let reply = loop {
                if let Some(reply) = worker.take() {
                    break reply;
                }
                assert!(
                    Instant::now() < deadline,
                    "bounded source worker decode deadline"
                );
                std::thread::sleep(Duration::from_millis(10));
            };
            assert_eq!(reply.identity, desired);
            let frame = reply.result.unwrap();
            assert_eq!(
                (frame.width, frame.height, frame.rgba.len()),
                (320, 180, 320 * 180 * 4)
            );
            let pixel = &frame.rgba[(90 * 320 + 160) * 4..][..4];
            assert!(
                pixel[channel] > 220 && pixel[1] < 20,
                "actual decoded source cursor {cursor}: {pixel:?}"
            );
            eprintln!(
                "REAL source worker request={request} cursor={cursor}: 320x180 RGBA center={pixel:?}"
            );
        }
        let green = bounded_media("independent project preview", |cancel| {
            let plan = render::timeline::compile(&project, &base).map_err(|e| e.to_string())?;
            render::timeline::preview(&plan, &tools, Frame(0), cancel).map_err(|e| e.to_string())
        });
        let pixel = &green.rgba[(20 * green.width as usize + 20) * 4..][..4];
        assert!(
            pixel[1] > 100 && pixel[0] < 20 && pixel[2] < 20,
            "project stays green, not source pixels: {pixel:?}"
        );
        eprintln!(
            "REAL isolated project preview green={pixel:?}; source cursor result is independent"
        );
        assert_eq!(
            (green.width, green.height, green.rgba.len()),
            (640, 360, 640 * 360 * 4)
        );
        drop(worker);
        drop(fixture);
        assert!(
            !base.exists(),
            "RAII fixture cleanup removed only the newly created directory"
        );
        eprintln!(
            "SELF-CONTAINED source fixture cleanup verified: {}",
            base.display()
        );
    }
}
