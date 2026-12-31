//! One video-only stream per scrub worker. Cached images and the render plan belong
//! to an immutable Studio snapshot, not to any individual, replaceable request.
use super::{CancelToken, Frame, Outcome, PreviewFrame, PreviewJob, Project};
use crate::{
    media::JobSpec,
    render::timeline::{self, TimelineRenderPlan},
    timeline::{Asset, Effects, Profile, TrackKind},
};
use std::{
    collections::{BTreeSet, VecDeque},
    io::Read,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

const CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_SKIP: i64 = 8;
const IDLE: Duration = Duration::from_secs(2);
const TIMEOUT: Duration = Duration::from_secs(30);

// Short-lived, desktop-only history for a cut that reveals a previously seen
// frame. A timeline index alone is not stable across ripple, undo or redo.
#[derive(PartialEq)]
struct PictureKey {
    generation: u64,
    profile: Profile,
    asset: Asset,
    file: PathBuf,
    stamp: (u64, SystemTime),
    ffmpeg: PathBuf,
    source: i64,
    effects: Effects,
}

#[derive(Default)]
pub(super) struct CutCache(VecDeque<(PictureKey, u64, PreviewFrame)>);

impl CutCache {
    fn frame(
        &mut self,
        session: &mut Session,
        job: &PreviewJob,
        key: PictureKey,
    ) -> Outcome<PreviewFrame> {
        if let Some(i) = self.0.iter().position(|(saved, _, _)| *saved == key) {
            let (saved, revision, image) = self.0.remove(i).unwrap();
            // Intra-revision reuse belongs to Recent. An explicit refresh with
            // a new snapshot at the same revision must still run the decoder.
            if revision != job.revision {
                self.0.push_front((saved, job.revision, image));
                session.recent.put(job.frame, self.0[0].2.clone());
                return Ok(self.0[0].2.clone());
            }
        }
        let image = session.decode(job, Instant::now() + TIMEOUT, Some(&key.file))?;
        let bytes = image.rgba.len();
        if bytes <= CACHE_BYTES && !job.cancel.is_cancelled() {
            while self.0.len() >= 4
                || self.0.iter().map(|(_, _, f)| f.rgba.len()).sum::<usize>() + bytes > CACHE_BYTES
            {
                self.0.pop_back();
            }
            self.0.push_front((key, job.revision, image.clone()));
        }
        Ok(image)
    }
}

struct Recent {
    frames: VecDeque<(Frame, PreviewFrame)>,
    limit: usize,
}

impl Recent {
    fn new(frame_bytes: usize) -> Self {
        // A validated plan has a single, fixed RGBA stride for every frame.
        Self {
            frames: VecDeque::new(),
            limit: (CACHE_BYTES / frame_bytes).max(1),
        }
    }

    fn get(&mut self, at: Frame) -> Option<PreviewFrame> {
        let i = self.frames.iter().position(|(index, _)| *index == at)?;
        let entry = self.frames.remove(i)?;
        self.frames.push_front(entry);
        Some(self.frames[0].1.clone())
    }

    fn put(&mut self, at: Frame, image: PreviewFrame) {
        if let Some(i) = self.frames.iter().position(|(index, _)| *index == at) {
            self.frames.remove(i);
        } else if self.frames.len() == self.limit {
            self.frames.pop_back();
        }
        self.frames.push_front((at, image));
    }
}

#[derive(Default)]
pub(super) struct Scrub {
    session: Option<Session>,
}

struct Session {
    project: Weak<Project>,
    generation: u64,
    revision: u64,
    base: PathBuf,
    ffmpeg: PathBuf,
    // Drop the child before the plan releases its graph files.
    decoder: Option<Decoder>,
    plan: TimelineRenderPlan,
    sources: Vec<(PathBuf, Option<(u64, SystemTime)>)>,
    recent: Recent,
    last_use: Instant,
}

impl Scrub {
    // Stop decoding the lookahead when Play or Export takes priority. Reuse
    // the validated plan and complete images if the next seek still matches.
    pub(super) fn pause_fill(&mut self) {
        if let Some(session) = &mut self.session {
            session.decoder = None;
        }
    }

    pub(super) fn preview(&mut self, job: &PreviewJob) -> Outcome<PreviewFrame> {
        self.monitor(job, None)
    }

    pub(super) fn monitor(
        &mut self,
        job: &PreviewJob,
        cache: Option<&mut CutCache>,
    ) -> Outcome<PreviewFrame> {
        if job.cancel.is_cancelled() {
            return Err("preview cancelled".into());
        }
        if !self.session.as_ref().is_some_and(|s| s.matches(job)) {
            self.session = None;
            let plan = compile(job)?;
            let p = &plan.project().profile;
            self.session = Some(Session {
                project: Arc::downgrade(&job.project),
                generation: job.generation,
                revision: job.revision,
                base: job.base.clone(),
                ffmpeg: job.tools.ffmpeg.clone(),
                decoder: None,
                recent: Recent::new(p.width as usize * p.height as usize * 4),
                // Split clips can share inputs. Check each unique source once per request.
                sources: plan
                    .inputs()
                    .iter()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(|path| (path.clone(), stamp(path)))
                    .collect(),
                plan,
                last_use: Instant::now(),
            });
        }
        let session = self.session.as_mut().unwrap();
        let result = if let Some(cache) = cache
            && let Some(key) = session.picture_key(job.frame)
        {
            cache.frame(session, job, key)
        } else {
            session.frame(job, Instant::now() + TIMEOUT)
        };
        session.last_use = Instant::now();
        result
    }

    // Called after publication, also on timed waits: playback invalidates the
    // snapshot without sending another preview request or waking this worker.
    pub(super) fn idle(&mut self) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        if session.project.strong_count() == 0 || session.last_use.elapsed() >= IDLE {
            self.session = None;
            return false;
        }
        if session
            .decoder
            .as_ref()
            .is_some_and(|d| d.next == session.plan.total_frames())
        {
            session.decoder = None;
        }
        true
    }
}

fn stamp(path: &std::path::Path) -> Option<(u64, SystemTime)> {
    let metadata = path.metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

fn compile(job: &PreviewJob) -> Outcome<TimelineRenderPlan> {
    timeline::compile(&job.project, &job.base).map_err(|e| e.to_string())
}

impl Session {
    // Only after compilation has validated the graph, resolved the media and
    // recorded its file stamps. Leave multi-layer content to the renderer.
    fn picture_key(&self, frame: Frame) -> Option<PictureKey> {
        let p = self.plan.project();
        if !self.plan.supports_scrub_window()
            || p.subtitle_tracks
                .iter()
                .any(|t| !t.hidden && !t.cues.is_empty())
            || p.tracks.iter().map(|t| t.clips.len()).sum::<usize>() != self.plan.inputs().len()
        {
            return None;
        }
        let mut layers = p
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
            .enumerate()
            .filter(|(_, (t, c))| {
                !t.hidden
                    && t.kind == TrackKind::Video
                    && c.start <= frame
                    && c.end().is_ok_and(|end| frame < end)
            });
        let (index, (_, clip)) = layers.next()?;
        if layers.next().is_some() {
            return None;
        }
        let asset = p.assets.get(&clip.asset_id)?;
        let file = &self.plan.inputs()[index];
        let stamp = self.sources.iter().find(|(path, _)| path == file)?.1?;
        let local = frame.0 - clip.start.0;
        let mut effects = clip.effects.clone();
        effects.offset.0 = effects.offset.0.checked_add(local)?;
        Some(PictureKey {
            generation: self.generation,
            profile: p.profile.clone(),
            asset: asset.clone(),
            file: file.clone(),
            stamp,
            ffmpeg: self.ffmpeg.clone(),
            source: clip.integer_source_frame(local)?,
            effects,
        })
    }

    fn matches(&self, job: &PreviewJob) -> bool {
        // Forced refresh creates a different Arc even at the same revision.
        self.project.ptr_eq(&Arc::downgrade(&job.project))
            && self.generation == job.generation
            && self.revision == job.revision
            && self.base == job.base
            && self.ffmpeg == job.tools.ffmpeg
            && self.last_use.elapsed() < IDLE
            && self
                .sources
                .iter()
                .all(|(path, old)| old.is_some() && *old == stamp(path))
    }

    fn frame(&mut self, job: &PreviewJob, deadline: Instant) -> Outcome<PreviewFrame> {
        self.decode(job, deadline, None)
    }

    fn decode(
        &mut self,
        job: &PreviewJob,
        deadline: Instant,
        input: Option<&std::path::Path>,
    ) -> Outcome<PreviewFrame> {
        if let Some(image) = self.recent.get(job.frame) {
            return Ok(image);
        }
        let nearby = self
            .decoder
            .as_ref()
            .is_some_and(|d| (d.next..=d.next + MAX_SKIP).contains(&job.frame.0));
        // A bounded window can end at a cut or in the middle of a forward
        // step. Consume an existing stream first, then open at most ONE new
        // window at the actual target; never retry a broken input in a loop.
        for reuse in [true, false] {
            if job.cancel.is_cancelled() || Instant::now() >= deadline {
                break;
            }
            if reuse {
                if !nearby {
                    continue;
                }
            } else {
                self.decoder = None;
                let grid = input.is_some_and(|file| super::proxy::verified_scrub(job, file));
                let build = |plan: &TimelineRenderPlan| {
                    if grid {
                        plan.grid_scrub_job(&job.tools, job.frame.0)
                    } else {
                        plan.scrub_job(&job.tools, job.frame.0)
                    }
                };
                let spec = match build(&self.plan) {
                    Ok(spec) => spec,
                    Err(_) => {
                        // Rotate a full stream-graph registry after the old child is reaped.
                        self.plan = compile(job)?;
                        let Ok(spec) = build(&self.plan) else {
                            break;
                        };
                        spec
                    }
                };
                if job.cancel.is_cancelled() {
                    break;
                }
                self.decoder = Decoder::start(spec, job).ok();
            }
            let Some(decoder) = &mut self.decoder else {
                break;
            };
            while let Some(image) = receive(decoder.frames.as_ref().unwrap(), &job.cancel, deadline)
            {
                // Every complete receive advances the index, even if the request
                // was cancelled concurrently. Partial reads never reach here.
                let index = Frame(decoder.next);
                decoder.next += 1;
                self.recent.put(index, image);
                if index == job.frame {
                    return Ok(self.recent.get(index).unwrap());
                }
            }
        }
        if job.cancel.is_cancelled() {
            return Err("preview cancelled".into());
        }
        self.decoder = None;
        // Give the independent one-frame graph a fresh budget even if the
        // streaming decoder used its entire deadline.
        let image = still(&self.plan, job, Instant::now() + TIMEOUT)?;
        self.recent.put(job.frame, image.clone());
        Ok(image)
    }
}

fn receive<T>(rx: &Receiver<T>, cancel: &CancelToken, deadline: Instant) -> Option<T> {
    while !cancel.is_cancelled() {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        match rx.recv_timeout(remaining.min(Duration::from_millis(4))) {
            Ok(value) => return Some(value),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}

fn still(plan: &TimelineRenderPlan, job: &PreviewJob, deadline: Instant) -> Outcome<PreviewFrame> {
    if Instant::now() >= deadline {
        return Err("preview decoder timed out".into());
    }
    // The one-shot runner polls a cancellation token, but has no own deadline.
    let stop = CancelToken::default();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::scope(|scope| {
        scope.spawn(|| {
            let result = timeline::preview(plan, &job.tools, job.frame, &stop);
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
        receive(&rx, &job.cancel, deadline).unwrap_or_else(|| {
            stop.cancel();
            Err("preview cancelled or timed out".into())
        })
    })
}

struct Decoder {
    child: Child,
    next: i64,
    frames: Option<Receiver<PreviewFrame>>,
    reader: Option<JoinHandle<()>>,
}

impl Decoder {
    fn start(spec: JobSpec, job: &PreviewJob) -> std::io::Result<Self> {
        if spec
            .executable
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        {
            return Err(std::io::Error::other("batch executables are not supported"));
        }
        let mut command = Command::new(spec.executable);
        command
            .args(spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        // Rendezvous: at most one physical frame is read ahead of demand. No
        // unbounded drain, no dependence on process exit to display a frame.
        let (tx, rx) = mpsc::sync_channel(0);
        let mut decoder = Self {
            child: command.spawn()?,
            next: job.frame.0,
            frames: Some(rx),
            reader: None,
        };
        let mut pipe = decoder.child.stdout.take().unwrap();
        let (width, height) = (job.project.profile.width, job.project.profile.height);
        decoder.reader = Some(thread::Builder::new().name("scrub-pipe".into()).spawn(
            move || {
                loop {
                    let mut rgba = vec![0; width as usize * height as usize * 4];
                    if pipe.read_exact(&mut rgba).is_err()
                        || tx
                            .send(PreviewFrame {
                                width,
                                height,
                                rgba,
                            })
                            .is_err()
                    {
                        break;
                    }
                }
            },
        )?);
        Ok(decoder)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // Release either possible reader wait (send or read_exact) before join.
        self.frames.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PreviewJob, PreviewSlot, start_preview};
    use crate::{
        media::{self, CancelToken, Toolchain},
        render::{PreviewFrame, timeline},
        timeline::{AssetId, Clip, Effects, Frame, Project, Rate, SourceFrame},
    };
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        sync::{Arc, Condvar, Mutex},
        thread,
        time::{Duration, Instant},
    };

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn moving(name: &str, rotate: bool) -> (Fixture, PreviewJob) {
        let tools = Toolchain::discover().unwrap();
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("scrub-{name}-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let dir = Fixture(base.clone());
        let path = base.join("moving.mkv");
        let output = Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x48:rate=24:duration=2",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo:d=2",
                "-c:v",
                "ffv1",
                "-pix_fmt",
                "bgr0",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
        assert!(asset.video.is_some() && asset.audio.is_some());
        asset.path = "moving.mkv".into();
        let mut project = Project::default();
        project.profile.width = 64;
        project.profile.height = 48;
        project.profile.frame_rate = Rate::new(30000, 1001).unwrap();
        let id = AssetId::new("moving").unwrap();
        project.assets.insert(id.clone(), asset);
        let mut effects = Effects::neutral(Frame(24));
        effects.x.value = 3;
        if rotate {
            effects.rotation.value = 21_000;
        }
        project.tracks[0].clips.push(Clip {
            id: "clip".into(),
            asset_id: id,
            start: Frame(2),
            in_frame: SourceFrame::new(7, 3).unwrap(),
            out_frame: SourceFrame::new(115, 3).unwrap(),
            speed: Rate::new(3, 2).unwrap(),
            effects,
        });
        let job = PreviewJob {
            generation: 1,
            revision: 1,
            request: 1,
            project: Arc::new(project),
            base,
            tools,
            frame: Frame(2),
            cancel: CancelToken::default(),
        };
        (dir, job)
    }

    struct Worker(Arc<(Mutex<PreviewSlot>, Condvar)>);
    impl Drop for Worker {
        fn drop(&mut self) {
            let mut state = self.0.0.lock().unwrap();
            state.stop = true;
            if let Some(cancel) = &state.active {
                cancel.cancel();
            }
            self.0.1.notify_one();
        }
    }
    impl Worker {
        fn seek(&self, job: &mut PreviewJob, at: i64) -> Result<PreviewFrame, String> {
            job.cancel.cancel();
            job.cancel = CancelToken::default();
            job.request += 1;
            self.0.0.lock().unwrap().pending = Some(PreviewJob {
                generation: job.generation,
                revision: job.revision,
                request: job.request,
                project: job.project.clone(),
                base: job.base.clone(),
                tools: job.tools.clone(),
                frame: Frame(at),
                cancel: job.cancel.clone(),
            });
            self.0.1.notify_one();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if let Some(reply) = self.0.0.lock().unwrap().completed.take() {
                    assert_eq!(reply.request, job.request);
                    return reply.result;
                }
                assert!(Instant::now() < deadline, "scrub worker stalled");
                thread::sleep(Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn recent_cut_cache_uses_source_and_effect_clock_and_rejects_missing_inputs() {
        let (_dir, mut job) = moving("cut-cache", false);
        let p = Arc::make_mut(&mut job.project);
        let clip = &mut p.tracks[0].clips[0];
        clip.speed = Rate::new(1, 1).unwrap();
        clip.in_frame = SourceFrame::integer(0);
        clip.out_frame = SourceFrame::integer(24);
        clip.effects.grayscale = true;
        job.frame = Frame(12);
        let mut scrub = super::Scrub::default();
        let mut cache = super::CutCache::default();
        let original = scrub.monitor(&job, Some(&mut cache)).unwrap();
        assert!(scrub.session.as_ref().unwrap().decoder.is_some());
        let p = Arc::make_mut(&mut job.project);
        let clip = &mut p.tracks[0].clips[0];
        clip.in_frame = SourceFrame::integer(10);
        clip.effects.offset = Frame(10);
        job.frame = Frame(2);
        job.revision += 1;
        let joined = scrub.monitor(&job, Some(&mut cache)).unwrap();
        let session = scrub.session.as_mut().unwrap();
        assert!(
            session.decoder.is_none(),
            "same source frame must not spawn FFmpeg"
        );
        assert!(session.recent.get(job.frame).unwrap().rgba == joined.rgba);
        let reference =
            timeline::preview(&session.plan, &job.tools, job.frame, &job.cancel).unwrap();
        assert!(joined.rgba == original.rgba && reference.rgba == joined.rgba);
        for change in 0..4 {
            job.revision += 1;
            let clip = &mut Arc::make_mut(&mut job.project).tracks[0].clips[0];
            match change {
                0 => clip.effects.offset = Frame(8),
                1 => clip.effects.grayscale = false,
                2 => clip.in_frame = SourceFrame::integer(11),
                _ => job.generation += 1,
            }
            let actual = scrub.monitor(&job, Some(&mut cache)).unwrap();
            let session = scrub.session.as_ref().unwrap();
            assert!(session.decoder.is_some(), "stale hit after change {change}");
            let expected =
                timeline::preview(&session.plan, &job.tools, job.frame, &job.cancel).unwrap();
            assert!(actual.rgba == expected.rgba);
        }
        assert_eq!(cache.0.len(), 4);
        scrub.session = None;
        fs::remove_file(job.base.join("moving.mkv")).unwrap();
        job.revision += 1;
        assert!(scrub.monitor(&job, Some(&mut cache)).is_err());
    }

    #[test]
    fn worker_reverses_from_cache_but_rejects_removed_media() {
        let (_dir, mut job) = moving("refresh", true);
        let worker = Worker(start_preview());
        let last = job.project.duration().unwrap().0 - 1;
        let previous = worker.seek(&mut job, last - 1).unwrap();
        let final_image = worker.seek(&mut job, last).unwrap();
        assert!(previous.rgba != final_image.rgba);
        let reverse = worker.seek(&mut job, last - 1).unwrap();
        assert!(previous.rgba == reverse.rgba);
        // The reply deliberately races final decoder cleanup. Windows forbids
        // deletion until FFmpeg releases the input; don't assume it already did.
        let deadline = Instant::now() + Duration::from_secs(3);
        while let Err(error) = fs::remove_file(job.base.join("moving.mkv")) {
            assert!(Instant::now() < deadline, "final input still open: {error}");
            thread::sleep(Duration::from_millis(5));
        }
        // Even without a new project identity the cached frame is obsolete.
        assert!(worker.seek(&mut job, last - 1).is_err());
    }

    #[test]
    fn idle_releases_the_whole_snapshot_even_if_studio_keeps_the_project() {
        let (_dir, job) = moving("idle", false);
        let mut scrub = super::Scrub::default();
        scrub.preview(&job).unwrap();
        scrub.session.as_mut().unwrap().last_use = Instant::now() - super::IDLE;
        assert!(!scrub.idle());
        assert!(scrub.session.is_none());
        assert_eq!(Arc::weak_count(&job.project), 0);
    }

    #[test]
    fn shutdown_removes_subtitle_plan_before_returning() {
        use crate::timeline::{SubtitleCue, SubtitleTrack};
        let (_dir, mut job) = moving("shutdown", false);
        let mut captions = SubtitleTrack::new("subs", "Subtitles");
        captions.cues.push(SubtitleCue {
            id: "caption".into(),
            start: Frame(2),
            end: Frame(8),
            text: "abc".into(),
            style: Default::default(),
        });
        Arc::make_mut(&mut job.project)
            .subtitle_tracks
            .push(captions);
        let worker = Worker(start_preview());
        worker.seek(&mut job, 2).unwrap();
        let scratch = job.base.join(".shotcut-rust-render");
        assert!(fs::read_dir(&scratch).unwrap().next().is_some());
        drop(worker);
        assert!(fs::read_dir(&scratch).unwrap().next().is_none());
    }

    #[test]
    fn bounded_recent_promotes_hits_and_keeps_at_least_one_frame() {
        let mut cache = super::Recent::new(super::CACHE_BYTES / 2);
        let put = |cache: &mut super::Recent, at| {
            cache.put(
                Frame(at),
                PreviewFrame {
                    width: 1,
                    height: 1,
                    rgba: vec![at as u8; 4],
                },
            );
        };
        put(&mut cache, 0);
        put(&mut cache, 1);
        assert_eq!(cache.get(Frame(0)).unwrap().rgba, [0; 4]);
        put(&mut cache, 2);
        assert!(cache.get(Frame(1)).is_none());
        assert!(cache.get(Frame(0)).is_some());
        let mut large = super::Recent::new(super::CACHE_BYTES + 1);
        put(&mut large, 0);
        put(&mut large, 1);
        assert!(large.get(Frame(0)).is_none());
        assert!(large.get(Frame(1)).is_some());
    }

    #[test]
    fn pending_cancel_preserves_index_and_nearby_steps_share_a_live_pipe() {
        let (_dir, mut job) = moving("pipe", true);
        let mut scrub = super::Scrub::default();
        let image = scrub.preview(&job).unwrap();
        let decoder = scrub.session.as_mut().unwrap().decoder.as_mut().unwrap();
        let pid = decoder.child.id();
        assert!(decoder.child.try_wait().unwrap().is_none());
        job.cancel.cancel();
        job.frame = Frame(5);
        assert!(scrub.preview(&job).is_err());
        for at in [6, 3, 7, 2] {
            job.cancel = CancelToken::default();
            job.frame = Frame(at);
            let actual = scrub.preview(&job).unwrap();
            let session = scrub.session.as_ref().unwrap();
            assert_eq!(session.decoder.as_ref().unwrap().child.id(), pid);
            let expected =
                timeline::preview(&session.plan, &job.tools, job.frame, &job.cancel).unwrap();
            assert!(
                expected.rgba == actual.rgba,
                "wrong transformed frame at {at}"
            );
            if at == 2 {
                assert!(image.rgba == actual.rgba);
            }
            job.cancel.cancel();
        }
        drop(job);
        assert!(!scrub.idle());
        assert!(scrub.session.is_none());
    }

    #[test]
    fn cancelled_or_stalled_receive_is_bounded_without_consuming_the_next_index() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let cancel = CancelToken::default();
        assert!(super::receive(&rx, &cancel, Instant::now()).is_none());
        tx.send(Frame(7)).unwrap();
        cancel.cancel();
        assert!(super::receive(&rx, &cancel, Instant::now() + Duration::from_secs(1)).is_none());
        assert_eq!(rx.try_recv().unwrap(), Frame(7));
    }

    #[test]
    fn bounded_window_excludes_broken_future_input() {
        let (_dir, mut job) = moving("fallback", false);
        let project = Arc::make_mut(&mut job.project);
        let mut later = project.tracks[0].clips[0].clone();
        let mut asset = project.assets[&later.asset_id].clone();
        asset.path = "broken.mkv".into();
        fs::write(job.base.join(&asset.path), b"invalid media").unwrap();
        later.start = Frame(50);
        later.id = "later".into();
        later.asset_id = AssetId::new("broken").unwrap();
        project.assets.insert(later.asset_id.clone(), asset);
        project.tracks[0].clips.push(later);
        let mut scrub = super::Scrub::default();
        let image = scrub.preview(&job).unwrap();
        let session = scrub.session.as_ref().unwrap();
        assert!(session.decoder.is_some());
        let expected =
            timeline::preview(&session.plan, &job.tools, job.frame, &job.cancel).unwrap();
        assert!(image.rgba == expected.rgba);
    }

    #[test]
    fn cut_restarts_at_target_and_expired_stream_still_has_fallback_time() {
        let (_dir, mut job) = moving("cut", false);
        let mut scrub = super::Scrub::default();
        job.frame = Frame(1); // Gap ends one frame before the first clip.
        scrub.preview(&job).unwrap();
        let pid = scrub
            .session
            .as_ref()
            .unwrap()
            .decoder
            .as_ref()
            .unwrap()
            .child
            .id();
        job.frame = Frame(3);
        let at_cut = scrub.preview(&job).unwrap();
        let s = scrub.session.as_mut().unwrap();
        assert_ne!(s.decoder.as_ref().unwrap().child.id(), pid);
        let expected = timeline::preview(&s.plan, &job.tools, job.frame, &job.cancel).unwrap();
        assert!(at_cut.rgba == expected.rgba);
        job.frame = Frame(4);
        let fallback = s.frame(&job, Instant::now()).unwrap();
        assert!(s.decoder.is_none());
        let expected = timeline::preview(&s.plan, &job.tools, job.frame, &job.cancel).unwrap();
        assert!(fallback.rgba == expected.rgba);
        let mut replacement = (*job.project).clone();
        replacement.tracks[0].clips[0].effects.x.value = 12;
        job.project = Arc::new(replacement);
        assert!(!s.matches(&job));
    }
    #[test]
    fn moving_av_exact_at_fractional_speed_and_final_frame() {
        let (_dir, mut job) = moving("speed", false);
        let plan = timeline::compile(&job.project, &job.base).unwrap();
        let worker = Worker(start_preview());
        let last = plan.total_frames() - 1;
        for at in [2, 3, 6, 4, 7, last - 1, last, last - 1] {
            let expected =
                timeline::preview(&plan, &job.tools, Frame(at), &CancelToken::default()).unwrap();
            let actual = worker.seek(&mut job, at).unwrap();
            assert!(expected.rgba == actual.rgba, "wrong scrub frame at {at}");
        }
    }
}
