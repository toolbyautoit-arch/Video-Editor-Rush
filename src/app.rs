//! GUI-independent editor state. Filesystem/process work is isolated to two fixed workers.
use crate::{
    domain::{self, AssetId, Edit, Frame, MediaAsset, Project},
    media::{self, CancelToken, SystemRunner, Toolchain},
    project_io,
    render::{self, ExportEvent, ExportHandle, PreviewFrame},
};
use std::{
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
};

type Outcome<T> = Result<T, String>;
enum Work {
    Import(PathBuf, PathBuf, Option<Toolchain>),
    Open(PathBuf),
    Save(PathBuf, Project, PathBuf),
    Export(PathBuf, Project, PathBuf, Toolchain, CancelToken),
}
struct Job {
    generation: u64,
    revision: u64,
    work: Work,
}
enum Done {
    Import(Outcome<MediaAsset>),
    Open(Outcome<(Project, PathBuf, Vec<PathBuf>)>),
    Save(Outcome<(Project, PathBuf)>),
    Export(CancelToken, Outcome<ExportHandle>),
}
struct Reply {
    generation: u64,
    revision: u64,
    done: Done,
}
struct PreviewJob {
    generation: u64,
    request: u64,
    project: Project,
    base: PathBuf,
    tools: Toolchain,
    frame: Frame,
    cancel: CancelToken,
}
struct PreviewReply {
    generation: u64,
    request: u64,
    result: Outcome<PreviewFrame>,
}
#[derive(Default)]
struct PreviewSlot {
    pending: Option<PreviewJob>,
    active: Option<CancelToken>,
    completed: Option<PreviewReply>,
    stop: bool,
}

pub struct EditorApp {
    pub project: Project,
    pub base_dir: PathBuf,
    pub selected: Option<usize>,
    pub playhead: i64,
    pub status: String,
    pub missing: Vec<PathBuf>,
    pub preview: Option<PreviewFrame>,
    pub preview_revision: u64,
    pub saving: bool,
    pub exporting: bool,
    pub export_progress: f32,
    tools: Option<Toolchain>,
    generation: Arc<AtomicU64>,
    revision_clock: Arc<AtomicU64>,
    revision: u64,
    request: u64,
    jobs: Option<SyncSender<Job>>,
    #[cfg(test)]
    reply_sender: mpsc::Sender<Reply>,
    replies: Receiver<Reply>,
    preview_slot: Arc<(Mutex<PreviewSlot>, Condvar)>,
    export_handle: Option<ExportHandle>,
    export_cancel: Option<CancelToken>,
    io_cancel: CancelToken,
}
impl EditorApp {
    pub fn new(tools: Option<Toolchain>, base_dir: PathBuf) -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        let revision_clock = Arc::new(AtomicU64::new(0));
        let io_cancel = CancelToken::default();
        let (jobs, work) = mpsc::sync_channel::<Job>(16);
        let (sender, replies) = mpsc::channel();
        let epoch = generation.clone();
        let revision_epoch = revision_clock.clone();
        let worker_cancel = io_cancel.clone();
        let worker_sender = sender.clone();
        thread::spawn(move || {
            while let Ok(job) = work.recv() {
                let stale_revision = !matches!(&job.work, Work::Import(..))
                    && job.revision != revision_epoch.load(Ordering::Acquire);
                if worker_cancel.is_cancelled()
                    || job.generation != epoch.load(Ordering::Acquire)
                    || stale_revision
                {
                    continue;
                }
                let done = match job.work {
                    Work::Import(path, base, tools) => Done::Import((|| {
                        let base = absolute(&base)?;
                        let input = if path.is_absolute() {
                            path
                        } else {
                            base.join(path)
                        };
                        let path = absolute(&input)?;
                        let relative = contained(&path, &base)?;
                        let tools = tools.ok_or("FFmpeg/ffprobe tools unavailable")?;
                        let info =
                            media::probe_with_runner(&path, &tools, &SystemRunner, &worker_cancel)
                                .map_err(|e| e.to_string())?;
                        Ok(MediaAsset {
                            path: relative,
                            info,
                        })
                    })()),
                    Work::Open(path) => Done::Open((|| {
                        let path = absolute(&path)?;
                        let (project, missing) =
                            project_io::load(&path).map_err(|e| e.to_string())?;
                        Ok((
                            project,
                            parent(&path),
                            missing
                                .missing
                                .into_iter()
                                .map(|m| m.resolved_path)
                                .collect(),
                        ))
                    })()),
                    Work::Save(path, project, base) => Done::Save((|| {
                        let path = destination(&path)?;
                        let new_base = parent(&path);
                        let project = rebase_project_for_save(&project, &base, &new_base)?;
                        if job.generation != epoch.load(Ordering::Acquire)
                            || job.revision != revision_epoch.load(Ordering::Acquire)
                        {
                            return Err("obsolete save request".into());
                        }
                        project_io::save_new(&path, &project).map_err(|e| e.to_string())?;
                        Ok((project, new_base))
                    })()),
                    Work::Export(path, project, base, tools, token) => {
                        let result = (|| {
                            if token.is_cancelled() {
                                return Err("export cancelled".into());
                            }
                            let plan =
                                render::compile(&project, &base).map_err(|e| e.to_string())?;
                            if token.is_cancelled()
                                || job.generation != epoch.load(Ordering::Acquire)
                                || job.revision != revision_epoch.load(Ordering::Acquire)
                            {
                                return Err("export cancelled or obsolete".into());
                            }
                            let handle = render::export::start_export_with_cancel(
                                plan,
                                tools,
                                path,
                                token.clone(),
                            )
                            .map_err(|e| e.to_string())?;
                            if token.is_cancelled() {
                                handle.cancel.cancel();
                                return Err("export cancelled".into());
                            }
                            Ok(handle)
                        })();
                        Done::Export(token, result)
                    }
                };
                if worker_sender
                    .send(Reply {
                        generation: job.generation,
                        revision: job.revision,
                        done,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let preview_slot = Arc::new((Mutex::new(PreviewSlot::default()), Condvar::new()));
        let slot = preview_slot.clone();
        thread::spawn(move || {
            loop {
                let job = {
                    let (lock, wake) = &*slot;
                    let mut state = lock.lock().unwrap();
                    while state.pending.is_none() && !state.stop {
                        state = wake.wait(state).unwrap();
                    }
                    if state.stop {
                        break;
                    }
                    let job = state.pending.take().unwrap();
                    state.active = Some(job.cancel.clone());
                    job
                };
                let result = render::compile(&job.project, &job.base)
                    .and_then(|p| render::preview(&p, &job.tools, job.frame, &job.cancel))
                    .map_err(|e| e.to_string());
                let (lock, wake) = &*slot;
                let mut state = lock.lock().unwrap();
                if !job.cancel.is_cancelled() {
                    state.completed = Some(PreviewReply {
                        generation: job.generation,
                        request: job.request,
                        result,
                    });
                }
                state.active = None;
                wake.notify_one();
            }
        });
        Self {
            project: Project::default(),
            base_dir,
            selected: None,
            playhead: 0,
            status: if tools.is_some() {
                "Ready — preview has no audio".into()
            } else {
                "FFmpeg/ffprobe unavailable — editing and project I/O remain available".into()
            },
            missing: vec![],
            preview: None,
            preview_revision: 0,
            saving: false,
            exporting: false,
            export_progress: 0.0,
            tools,
            generation,
            revision_clock,
            revision: 0,
            request: 0,
            jobs: Some(jobs),
            #[cfg(test)]
            reply_sender: sender,
            replies,
            preview_slot,
            export_handle: None,
            export_cancel: None,
            io_cancel,
        }
    }
    fn enqueue(&mut self, work: Work) -> bool {
        let job = Job {
            generation: self.generation.load(Ordering::Acquire),
            revision: self.revision,
            work,
        };
        let sent = self.jobs.as_ref().is_some_and(|s| s.try_send(job).is_ok());
        if !sent {
            self.status = "Error: background queue is full or unavailable".into();
        }
        sent
    }
    fn bump_revision(&mut self) {
        self.saving = false;
        self.cancel_export();
        self.revision = self.revision.wrapping_add(1);
        self.revision_clock.store(self.revision, Ordering::Release);
    }
    fn bump_generation(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.bump_revision();
    }
    fn invalidate_preview(&mut self) {
        self.request = self.request.wrapping_add(1);
        self.preview = None;
        self.preview_revision = self.preview_revision.wrapping_add(1);
        let mut s = self.preview_slot.0.lock().unwrap();
        if let Some(c) = &s.active {
            c.cancel();
        }
        if let Some(p) = s.pending.take() {
            p.cancel.cancel();
        }
        s.completed = None;
    }
    fn request_preview(&mut self) {
        self.invalidate_preview();
        let Some(tools) = self.tools.clone() else {
            return;
        };
        if self.project.track.clips.is_empty() {
            return;
        }
        let job = PreviewJob {
            generation: self.generation.load(Ordering::Acquire),
            request: self.request,
            project: self.project.clone(),
            base: self.base_dir.clone(),
            tools,
            frame: Frame(self.playhead),
            cancel: CancelToken::default(),
        };
        self.preview_slot.0.lock().unwrap().pending = Some(job);
        self.preview_slot.1.notify_one();
    }
    fn clamp(&mut self) {
        let len = self.project.track.clips.len();
        self.selected = self
            .selected
            .and_then(|i| if len == 0 { None } else { Some(i.min(len - 1)) });
        self.playhead = self.playhead.clamp(
            0,
            self.project
                .duration()
                .map(|d| d.0.saturating_sub(1).max(0))
                .unwrap_or(0),
        );
    }
    pub fn import(&mut self, path: PathBuf) {
        if self.saving {
            self.status = "Error: cannot import while a project save is pending".into();
            return;
        }
        self.status = "Importing…".into();
        self.enqueue(Work::Import(
            path,
            self.base_dir.clone(),
            self.tools.clone(),
        ));
    }
    pub fn append(&mut self, asset_id: AssetId) {
        let d = self
            .project
            .assets
            .get(&asset_id)
            .ok_or_else(|| format!("unknown asset: {asset_id}"))
            .and_then(|a| {
                a.info
                    .duration_at(self.project.profile.frame_rate)
                    .map_err(|e| e.to_string())
            });
        match d {
            Ok(out_frame) => self.edit(Edit::Append {
                asset_id,
                in_frame: Frame(0),
                out_frame,
            }),
            Err(e) => self.status = format!("Error: {e}"),
        }
    }
    pub fn edit(&mut self, edit: Edit) {
        let selection = match &edit {
            Edit::Append { .. } => Some(self.project.track.clips.len()),
            Edit::Reorder { from, to } if self.selected == Some(*from) => Some(*to),
            _ => self.selected,
        };
        match domain::apply(&self.project, edit) {
            Ok(project) => {
                self.cancel_export();
                self.project = project;
                self.selected = selection;
                self.bump_revision();
                self.clamp();
                self.status = "Edited".into();
                self.request_preview();
            }
            Err(e) => self.status = format!("Error: {e}"),
        }
    }
    pub fn seek(&mut self, frame: i64) {
        self.playhead = frame;
        self.clamp();
        self.request_preview();
    }
    pub fn save(&mut self, path: PathBuf) {
        if self.saving {
            self.status = "Error: a project save is already pending".into();
            return;
        }
        self.status = "Saving new project (never overwrites).".into();
        self.saving = self.enqueue(Work::Save(
            path,
            self.project.clone(),
            self.base_dir.clone(),
        ));
    }
    pub fn open(&mut self, path: PathBuf) {
        self.cancel_export();
        self.bump_generation();
        self.invalidate_preview();
        self.status = "Opening…".into();
        self.enqueue(Work::Open(path));
    }
    pub fn export(&mut self, path: PathBuf) {
        if self.exporting {
            self.status = "Error: an export is already running".into();
            return;
        }
        self.cancel_export();
        let Some(tools) = self.tools.clone() else {
            self.status = "Error: FFmpeg tools unavailable".into();
            return;
        };
        let cancel = CancelToken::default();
        self.export_cancel = Some(cancel.clone());
        self.exporting = true;
        self.export_progress = 0.0;
        self.status = "Preparing export…".into();
        if !self.enqueue(Work::Export(
            path,
            self.project.clone(),
            self.base_dir.clone(),
            tools,
            cancel,
        )) {
            self.exporting = false;
            if let Some(cancel) = self.export_cancel.take() {
                cancel.cancel();
            }
        }
    }
    pub fn cancel_export(&mut self) {
        if let Some(c) = self.export_cancel.take() {
            c.cancel();
        }
        if let Some(h) = self.export_handle.take() {
            h.cancel.cancel();
        }
        if self.exporting {
            self.status = "Export cancelled".into();
        }
        self.exporting = false;
    }
    pub fn poll(&mut self) {
        while let Ok(reply) = self.replies.try_recv() {
            if reply.generation != self.generation.load(Ordering::Acquire) {
                continue;
            }
            match reply.done {
                Done::Import(result) => match result {
                    Ok(asset) => {
                        if self.project.assets.values().any(|a| a.path == asset.path) {
                            self.status = "Media already imported".into();
                            continue;
                        }
                        let mut n = self.project.assets.len();
                        let id = loop {
                            let id = AssetId::new(format!("asset-{n}")).unwrap();
                            if !self.project.assets.contains_key(&id) {
                                break id;
                            }
                            n += 1;
                        };
                        self.project.assets.insert(id, asset);
                        self.bump_revision();
                        self.status = "Imported".into();
                    }
                    Err(e) => self.status = format!("Error importing: {e}"),
                },
                Done::Open(result) if reply.revision == self.revision => match result {
                    Ok((p, base, missing)) => {
                        self.project = p;
                        self.base_dir = base;
                        self.missing = missing;
                        self.selected = None;
                        self.playhead = 0;
                        self.bump_generation();
                        self.status = if self.missing.is_empty() {
                            "Project opened".into()
                        } else {
                            format!("Project opened: {} missing media files", self.missing.len())
                        };
                        self.request_preview();
                    }
                    Err(e) => self.status = format!("Error opening: {e}"),
                },
                Done::Save(result) if reply.revision == self.revision => {
                    self.saving = false;
                    match result {
                        Ok((p, base)) => {
                            self.project = p;
                            self.base_dir = base;
                            self.bump_generation();
                            self.status = "Project saved".into();
                            self.request_preview();
                        }
                        Err(e) => self.status = format!("Error saving: {e}"),
                    }
                }
                Done::Export(cancel, result) if !cancel.is_cancelled() => match result {
                    Ok(h)
                        if reply.generation == self.generation.load(Ordering::Acquire)
                            && reply.revision == self.revision =>
                    {
                        self.export_handle = Some(h);
                        self.status = "Exporting…".into();
                    }
                    Ok(h) => {
                        h.cancel.cancel();
                        self.exporting = false;
                    }
                    Err(e) => {
                        self.exporting = false;
                        self.status = format!("Error exporting: {e}");
                    }
                },
                _ => {}
            }
        }
        let preview = self.preview_slot.0.lock().unwrap().completed.take();
        if let Some(r) = preview
            .filter(|r| r.generation == self.generation.load(Ordering::Acquire))
            .filter(|r| r.request == self.request)
        {
            match r.result {
                Ok(frame) => {
                    self.preview = Some(frame);
                    self.preview_revision = self.preview_revision.wrapping_add(1);
                }
                Err(e) => self.status = format!("Error previewing: {e}"),
            }
        }
        let mut terminal = false;
        if let Some(h) = &self.export_handle {
            loop {
                match h.events.try_recv() {
                    Ok(ExportEvent::Progress(p)) => self.export_progress = p.clamp(0.0, 1.0),
                    Ok(ExportEvent::Completed(p)) => {
                        self.export_progress = 1.0;
                        self.status = format!("Exported {}", p.display());
                        terminal = true;
                        break;
                    }
                    Ok(ExportEvent::Cancelled) => {
                        self.status = "Export cancelled".into();
                        terminal = true;
                        break;
                    }
                    Ok(ExportEvent::Failed(e)) => {
                        self.status = format!("Error exporting: {e}");
                        terminal = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.status = "Error: export worker disconnected".into();
                        terminal = true;
                        break;
                    }
                }
            }
        }
        if terminal {
            self.export_handle = None;
            self.export_cancel = None;
            self.exporting = false;
        }
    }
}
impl Drop for EditorApp {
    fn drop(&mut self) {
        self.cancel_export();
        self.io_cancel.cancel();
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.invalidate_preview();
        self.preview_slot.0.lock().unwrap().stop = true;
        self.preview_slot.1.notify_one();
        self.jobs.take();
    }
}
fn parent(p: &Path) -> PathBuf {
    p.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf()
}
fn absolute(p: &Path) -> Outcome<PathBuf> {
    std::fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))
}
fn destination(p: &Path) -> Outcome<PathBuf> {
    Ok(absolute(&parent(p))?.join(p.file_name().ok_or("destination must name a file")?))
}
fn contained(path: &Path, base: &Path) -> Outcome<PathBuf> {
    path.strip_prefix(base)
        .ok()
        .filter(|p| {
            !p.as_os_str().is_empty()
                && p.components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        })
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            "media is outside selected project base; copying and parent traversal are not supported"
                .into()
        })
}
/// Rebase real source paths; never copy files. Called by the save worker.
pub fn rebase_project_for_save(
    project: &Project,
    old_base: &Path,
    new_base: &Path,
) -> Outcome<Project> {
    let old = absolute(old_base)?;
    let new = absolute(new_base)?;
    let mut result = project.clone();
    for asset in result.assets.values_mut() {
        let source = absolute(&old.join(&asset.path))?;
        asset.path = contained(&source, &new)?;
    }
    domain::validate(&result).map_err(|e| e.to_string())?;
    Ok(result)
}

#[cfg(test)]
mod generation_tests {
    use super::*;
    fn project() -> Project {
        Project::default()
    }
    fn queued_app() -> (EditorApp, Receiver<Job>) {
        let mut app = EditorApp::new(None, PathBuf::from("."));
        let (sender, receiver) = mpsc::sync_channel(1);
        app.jobs = Some(sender);
        (app, receiver)
    }
    #[test]
    fn pending_save_rejects_import_and_duplicate_without_enqueue() {
        let (mut app, jobs) = queued_app();
        app.save("new.json".into());
        assert!(app.saving);
        assert!(matches!(jobs.try_recv().unwrap().work, Work::Save(..)));
        app.import("clip.mp4".into());
        assert_eq!(
            app.status,
            "Error: cannot import while a project save is pending"
        );
        app.save("duplicate.json".into());
        assert_eq!(app.status, "Error: a project save is already pending");
        assert!(jobs.try_recv().is_err());
        assert!(app.saving);
    }
    #[test]
    fn save_success_and_error_clear_pending_and_allow_import() {
        for success in [true, false] {
            let (mut app, jobs) = queued_app();
            app.save("new.json".into());
            let job = jobs.try_recv().unwrap();
            app.reply_sender
                .send(Reply {
                    generation: job.generation,
                    revision: job.revision,
                    done: Done::Save(if success {
                        Ok((project(), "new-base".into()))
                    } else {
                        Err("save failed".into())
                    }),
                })
                .unwrap();
            app.poll();
            assert!(!app.saving);
            assert_eq!(
                app.status,
                if success {
                    "Project saved"
                } else {
                    "Error saving: save failed"
                }
            );
            app.import("clip.mp4".into());
            let import = jobs.try_recv().unwrap();
            let Work::Import(_, base, _) = import.work else {
                panic!("expected import")
            };
            assert_eq!(base, app.base_dir);
        }
    }
    #[test]
    fn save_enqueue_rejection_does_not_leave_pending_flag() {
        let (mut app, _jobs) = queued_app();
        app.enqueue(Work::Open("unused.json".into()));
        app.save("new.json".into());
        assert!(!app.saving);
        assert!(app.status.contains("queue is full"));
        app.jobs = None;
        app.save("new.json".into());
        assert!(!app.saving);
    }
    #[test]
    fn import_revision_and_open_invalidate_save_without_stuck_flag() {
        for open in [true, false] {
            let (mut app, jobs) = queued_app();
            app.save("new.json".into());
            let job = jobs.try_recv().unwrap();
            if open {
                app.open("other.json".into());
                jobs.try_recv().unwrap();
            } else {
                app.reply_sender
                    .send(Reply {
                        generation: job.generation,
                        revision: job.revision,
                        done: Done::Import(Ok(MediaAsset {
                            path: "prior-import.mp4".into(),
                            info: crate::domain::MediaInfo {
                                duration: Frame(1),
                                video: crate::domain::VideoInfo {
                                    stream_index: 0,
                                    width: 32,
                                    height: 32,
                                    frame_rate: crate::domain::Rate::new(30, 1).unwrap(),
                                    time_base: crate::domain::Rate::new(1, 30).unwrap(),
                                    start_pts: 0,
                                },
                                audio: None,
                            },
                        })),
                    })
                    .unwrap();
                app.poll();
            }
            assert!(!app.saving);
            app.save("current.json".into());
            jobs.try_recv().unwrap();
            app.reply_sender
                .send(Reply {
                    generation: job.generation,
                    revision: job.revision,
                    done: Done::Save(Ok((project(), "obsolete-base".into()))),
                })
                .unwrap();
            app.poll();
            assert!(app.saving, "old reply must not clear a newer save");
            assert_ne!(app.base_dir, PathBuf::from("obsolete-base"));
        }
    }
    #[test]
    fn stale_open_reply_is_ignored() {
        // Keep real filesystem replies out of this unit test: an invalid edit
        // does not advance the revision, so the real open error is still current.
        let (mut app, jobs) = queued_app();
        let original_project = app.project.clone();
        let original_base = app.base_dir.clone();
        app.open(PathBuf::from("old.json"));
        let old = jobs.try_recv().unwrap();
        app.edit(Edit::RippleDelete { clip: 0 });
        let edit_error = app.status.clone();
        assert!(edit_error.starts_with("Error: "));

        // Preserve the original stale-revision regression independently of I/O.
        app.reply_sender
            .send(Reply {
                generation: old.generation,
                revision: old.revision.wrapping_sub(1),
                done: Done::Open(Ok((project(), PathBuf::from("old"), vec![]))),
            })
            .unwrap();
        app.poll();
        assert_eq!(app.project, original_project);
        assert_eq!(app.base_dir, original_base);
        assert_eq!(app.status, edit_error);

        app.open(PathBuf::from("new.json"));
        let current = jobs.try_recv().unwrap();
        let opening = app.status.clone();
        // A's success and error must both be ignored after B has been requested.
        for result in [
            Ok((project(), PathBuf::from("old"), vec![])),
            Err("old.json: file not found".into()),
        ] {
            app.reply_sender
                .send(Reply {
                    generation: old.generation,
                    revision: old.revision,
                    done: Done::Open(result),
                })
                .unwrap();
            app.poll();
            assert_eq!(app.project, original_project);
            assert_eq!(app.base_dir, original_base);
            assert_eq!(app.status, opening);
            assert_eq!(app.generation.load(Ordering::Acquire), current.generation);
        }

        app.reply_sender
            .send(Reply {
                generation: current.generation,
                revision: current.revision,
                done: Done::Open(Err("new.json: file not found".into())),
            })
            .unwrap();
        app.poll();
        assert_eq!(app.project, original_project);
        assert_eq!(app.base_dir, original_base);
        assert_eq!(app.status, "Error opening: new.json: file not found");
    }
    #[test]
    fn import_revision_cancels_pending_and_active_export() {
        for active in [false, true] {
            let mut app = EditorApp::new(None, PathBuf::from("."));
            let cancel = CancelToken::default();
            app.export_cancel = Some(cancel.clone());
            app.exporting = true;
            let (_events, receiver) = mpsc::channel();
            if active {
                app.export_handle = Some(ExportHandle {
                    cancel: cancel.clone(),
                    events: receiver,
                });
            }
            let asset = MediaAsset {
                path: "import.mp4".into(),
                info: crate::domain::MediaInfo {
                    duration: Frame(1),
                    video: crate::domain::VideoInfo {
                        stream_index: 0,
                        width: 32,
                        height: 32,
                        frame_rate: crate::domain::Rate::new(30, 1).unwrap(),
                        time_base: crate::domain::Rate::new(1, 30).unwrap(),
                        start_pts: 0,
                    },
                    audio: None,
                },
            };
            app.reply_sender
                .send(Reply {
                    generation: 0,
                    revision: 0,
                    done: Done::Import(Ok(asset)),
                })
                .unwrap();
            app.poll();
            assert!(cancel.is_cancelled());
            assert!(!app.exporting);
            assert!(app.export_cancel.is_none());
            assert!(app.export_handle.is_none());
            assert_eq!(app.revision, 1);
            assert_eq!(app.status, "Imported");
        }
    }
    #[test]
    fn full_queue_clears_export_setup() {
        let tools = Toolchain {
            ffmpeg: "missing-ffmpeg".into(),
            ffprobe: "missing-ffprobe".into(),
        };
        let mut app = EditorApp::new(Some(tools), PathBuf::from("."));
        let (sender, _receiver) = mpsc::sync_channel(1);
        sender
            .try_send(Job {
                generation: 0,
                revision: 0,
                work: Work::Open("unused.json".into()),
            })
            .unwrap();
        app.jobs = Some(sender);
        app.export("unused.mp4".into());
        assert!(!app.exporting);
        assert!(app.export_cancel.is_none());
        assert!(app.export_handle.is_none());
        assert!(app.status.contains("queue is full"));
    }
    #[test]
    fn stale_preview_request_is_ignored() {
        let mut app = EditorApp::new(None, PathBuf::from("."));
        let generation = app.generation.load(Ordering::Acquire);
        app.seek(0);
        app.preview_slot.0.lock().unwrap().completed = Some(PreviewReply {
            generation,
            request: app.request.wrapping_sub(1),
            result: Ok(PreviewFrame {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            }),
        });
        app.poll();
        assert!(app.preview.is_none());
        assert_eq!(app.preview_revision, 1);
    }
}
