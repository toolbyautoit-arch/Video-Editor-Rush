//! Canonical GUI-independent editor controller. Blocking work never runs on the UI thread.
use crate::{
    document_io,
    media::{self, CancelToken, Toolchain},
    playback::{self, PlaybackHandle, PlaybackStatus},
    render::{
        self, ExportEvent, ExportHandle, PreviewFrame,
        timeline::{ExportResolution, ExportSettings},
    },
    subtitle_io,
    timeline::{
        self, Asset, AssetId, Clip, Edit, Effects, Frame, Profile, Project, Rate, Track, TrackKind,
    },
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
};

mod chapter_files;
mod chapters;
use chapters::PendingChapters;
mod extras;
mod managed_import;
mod media_bins;
mod missing_search;
pub use missing_search::MissingSearchReport;
use missing_search::PendingSearch;
mod relink;
use relink::PendingRelink;
mod source_range;
mod subtitle_files;
mod tracks;
pub use tracks::TrackPlacement;
mod workers;
#[cfg(test)]
use crate::timeline::SourceFrame;
use workers::*;
const HISTORY_LIMIT: usize = 100;
const IO_CAPACITY: usize = 16;
type Outcome<T> = Result<T, String>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub track: String,
    pub clip: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtraSelection {
    Transition(String),
    Subtitle { track: String, cue: String },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobState {
    Preparing,
    Running,
    Completed,
    Cancelled,
    Failed,
}
#[derive(Clone, Debug, PartialEq)]
pub struct JobRecord {
    pub id: u64,
    pub destination: PathBuf,
    pub state: JobState,
    pub progress: f32,
    pub message: String,
}
#[derive(Clone)]
struct Snapshot {
    project: Project,
    missing: Vec<PathBuf>,
    selected: Option<Selection>,
    extra: Option<ExtraSelection>,
    selected_track: String,
    playhead: i64,
}
#[derive(Clone)]
struct Clipboard {
    clip: Clip,
    kind: TrackKind,
}

// Retained across pending -> active -> successful publication/acceptance. The
// shared token and terminal error check make this more than a playhead cache.
struct PreviewIdentity {
    generation: u64,
    revision: u64,
    request: u64,
    frame: Frame,
    cancel: CancelToken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AudioStatus {
    Idle,
    Initializing,
    Active,
    Unavailable,
}
/// One open canonical document. Public fields are observations; GUI changes use methods.
pub struct Studio {
    pub project: Project,
    pub base_dir: PathBuf,
    pub selected: Option<Selection>,
    extra: Option<ExtraSelection>,
    pub selected_track: String,
    pub playhead: i64,
    pub status: String,
    pub missing: Vec<PathBuf>,
    pub preview: Option<PreviewFrame>,
    pub preview_revision: u64,
    pub saving: bool,
    pub exporting: bool,
    pub export_progress: f32,
    pub playing: bool,
    pub audio_available: bool,
    pub dirty: bool,
    pub document_path: Option<PathBuf>,
    pub export_options: render::timeline::ExportOptions,
    pub jobs: Vec<JobRecord>,
    tools: Option<Toolchain>,
    saved_project: Project,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    clipboard: Option<Clipboard>,
    next_id: u64,
    used_ids: HashSet<String>,
    next_ticket: u64,
    pending_save: Option<u64>,
    pending_chapters: Option<PendingChapters>,
    pending_relink: Option<PendingRelink>,
    pending_search: Option<PendingSearch>,
    last_missing_search_report: Option<MissingSearchReport>,
    pending_imports: HashSet<PathBuf>,
    pending_subtitles: HashSet<u64>,
    generation: Arc<AtomicU64>,
    revision_clock: Arc<AtomicU64>,
    revision: u64,
    request: u64,
    sender: Option<SyncSender<Job>>,
    replies: Receiver<Reply>,
    preview_slot: Arc<(Mutex<PreviewSlot>, Condvar)>,
    preview_identity: Option<PreviewIdentity>,
    shutdown: CancelToken,
    // Cloned into each queued import; replacement cancels both queued and active
    // probes without treating ordinary timeline revisions as document changes.
    import_cancel: CancelToken,
    export_handle: Option<ExportHandle>,
    export_cancel: Option<CancelToken>,
    active_export: Option<u64>,
    export_description: Option<String>,
    playback_handle: Option<PlaybackHandle>,
    playback_cancel: Option<CancelToken>,
    playback_paused: Option<Arc<AtomicBool>>,
    playback_request: u64,
    #[cfg(test)]
    reply_sender: SyncSender<Reply>,
}
impl Studio {
    pub fn new(tools: Option<Toolchain>, base_dir: PathBuf) -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        let revision_clock = Arc::new(AtomicU64::new(0));
        let shutdown = CancelToken::default();
        let (sender, replies, reply_sender) =
            start_io(generation.clone(), revision_clock.clone(), shutdown.clone());
        let preview_slot = start_preview();
        let project = Project::default();
        let mut result = Self {
            saved_project: project.clone(),
            project,
            base_dir,
            selected: None,
            extra: None,
            selected_track: "track-1".into(),
            playhead: 0,
            status: if tools.is_some() {
                "Ready".into()
            } else {
                "FFmpeg/ffprobe unavailable; editing and project I/O remain available".into()
            },
            missing: vec![],
            preview: None,
            preview_revision: 0,
            saving: false,
            exporting: false,
            export_progress: 0.0,
            playing: false,
            audio_available: false,
            dirty: false,
            document_path: None,
            export_options: Default::default(),
            jobs: vec![],
            tools,
            undo: vec![],
            redo: vec![],
            clipboard: None,
            next_id: 0,
            used_ids: HashSet::new(),
            next_ticket: 0,
            pending_save: None,
            pending_chapters: None,
            pending_relink: None,
            pending_search: None,
            last_missing_search_report: None,
            pending_imports: HashSet::new(),
            pending_subtitles: HashSet::new(),
            generation,
            revision_clock,
            revision: 0,
            request: 0,
            sender: Some(sender),
            replies,
            preview_slot,
            preview_identity: None,
            shutdown,
            import_cancel: CancelToken::default(),
            export_handle: None,
            export_cancel: None,
            active_export: None,
            export_description: None,
            playback_handle: None,
            playback_cancel: None,
            playback_paused: None,
            playback_request: 0,
            #[cfg(test)]
            reply_sender,
        };
        #[cfg(not(test))]
        let _ = reply_sender;
        result.remember_ids();
        result
    }
    pub fn selected_clip(&self) -> Option<&Clip> {
        let s = self.selected.as_ref()?;
        self.project
            .track(&s.track)?
            .clips
            .iter()
            .find(|c| c.id == s.clip)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn can_paste(&self) -> bool {
        self.clipboard
            .as_ref()
            .is_some_and(|c| self.project.assets.contains_key(&c.clip.asset_id))
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            missing: self.missing.clone(),
            selected: self.selected.clone(),
            extra: self.extra.clone(),
            selected_track: self.selected_track.clone(),
            playhead: self.playhead,
        }
    }
    fn restore(&mut self, s: Snapshot) {
        self.project = s.project;
        self.missing = s.missing;
        self.invalidate_preview(true);
        self.selected = s.selected;
        self.extra = s.extra;
        self.selected_track = s.selected_track;
        self.playhead = s.playhead;
        self.changed();
    }
    fn push_history(stack: &mut Vec<Snapshot>, s: Snapshot) {
        if stack.len() == HISTORY_LIMIT {
            stack.remove(0);
        }
        stack.push(s);
    }
    fn remember_ids(&mut self) {
        for bin in &self.project.media_bins {
            self.used_ids.insert(bin.id.clone());
        }
        for t in &self.project.tracks {
            self.used_ids.insert(t.id.clone());
            for c in &t.clips {
                self.used_ids.insert(c.id.clone());
            }
        }
        for t in &self.project.transitions {
            self.used_ids.insert(t.id.clone());
        }
        for t in &self.project.subtitle_tracks {
            self.used_ids.insert(t.id.clone());
            for c in &t.cues {
                self.used_ids.insert(c.id.clone());
            }
        }
        for id in self.project.assets.keys() {
            self.used_ids.insert(id.as_str().into());
        }
    }
    fn allocate(&mut self, kind: &str) -> String {
        self.remember_ids();
        loop {
            self.next_id = self
                .next_id
                .checked_add(1)
                .expect("Studio identifier space exhausted");
            let id = format!("studio-{kind}-{}", self.next_id);
            if self.used_ids.insert(id.clone()) {
                return id;
            }
        }
    }
    fn ticket(&mut self) -> u64 {
        self.next_ticket = self
            .next_ticket
            .checked_add(1)
            .expect("Studio request space exhausted");
        self.next_ticket
    }
    fn enqueue(&mut self, ticket: u64, work: Work) -> bool {
        let job = Job {
            generation: self.generation.load(Ordering::Acquire),
            revision: self.revision,
            ticket,
            work,
        };
        if self
            .sender
            .as_ref()
            .is_some_and(|s| s.try_send(job).is_ok())
        {
            true
        } else {
            self.status = "Error: background queue is full or unavailable".into();
            false
        }
    }
    fn invalidate_preview(&mut self, clear: bool) {
        if let Some(identity) = self.preview_identity.take() {
            identity.cancel.cancel();
        }
        self.request = self.request.wrapping_add(1);
        let mut slot = self.preview_slot.0.lock().unwrap();
        if let Some(c) = &slot.active {
            c.cancel();
        }
        if let Some(p) = slot.pending.take() {
            p.cancel.cancel();
        }
        slot.completed = None;
        if clear {
            self.preview = None;
            self.preview_revision = self.preview_revision.wrapping_add(1);
        }
    }
    fn request_preview(&mut self) {
        self.invalidate_preview(false);
        let Ok(duration) = self.project.duration() else {
            return;
        };
        if duration.0 <= 0 {
            self.preview = None;
            self.preview_revision = self.preview_revision.wrapping_add(1);
            return;
        }
        let Some(tools) = self.tools.clone() else {
            return;
        };
        let job = PreviewJob {
            generation: self.generation.load(Ordering::Acquire),
            revision: self.revision,
            request: self.request,
            project: self.project.clone(),
            base: self.base_dir.clone(),
            tools,
            frame: Frame(self.playhead.min(duration.0 - 1)),
            cancel: CancelToken::default(),
        };
        self.preview_identity = Some(PreviewIdentity {
            generation: job.generation,
            revision: job.revision,
            request: job.request,
            frame: job.frame,
            cancel: job.cancel.clone(),
        });
        self.preview_slot.0.lock().unwrap().pending = Some(job);
        self.preview_slot.1.notify_one();
    }
    fn has_valid_preview(&self) -> bool {
        let Some(identity) = &self.preview_identity else {
            return false;
        };
        let Ok(duration) = self.project.duration() else {
            return false;
        };
        if duration.0 <= 0
            || identity.generation != self.generation.load(Ordering::Acquire)
            || identity.revision != self.revision
            || identity.request != self.request
            || identity.frame != Frame(self.playhead.min(duration.0 - 1))
        {
            return false;
        }
        // Synchronize with the worker's active -> completed transition so an
        // unpolled failure permits retry, while success keeps its identity.
        let slot = self.preview_slot.0.lock().unwrap();
        !identity.cancel.is_cancelled()
            && !slot.stop
            && !slot.completed.as_ref().is_some_and(|r| {
                r.generation == identity.generation
                    && r.revision == identity.revision
                    && r.request == identity.request
                    && r.result.is_err()
            })
    }
    fn invalidate_generation(&mut self) {
        // Generation-obsolete queued jobs may be skipped without a reply.
        self.pending_chapters = None;
        self.cancel_relink();
        self.stop_playback();
        self.cancel_export();
        self.import_cancel.cancel();
        self.import_cancel = CancelToken::default();
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.pending_imports.clear();
        self.pending_subtitles.clear();
        self.pending_save = None;
        self.saving = false;
    }
    fn changed(&mut self) {
        self.pending_chapters = None;
        self.cancel_relink();
        self.stop_playback();
        self.cancel_export();
        self.revision = self.revision.wrapping_add(1);
        self.revision_clock.store(self.revision, Ordering::Release);
        self.remember_ids();
        self.clamp();
        self.dirty = self.project != self.saved_project;
        self.request_preview();
    }
    fn clamp(&mut self) {
        self.clamp_extra();
        if let Some(s) = &mut self.selected {
            if let Some((t, _)) = self.project.find_clip(&s.clip) {
                s.track = t.id.clone();
            } else {
                self.selected = None;
            }
        }
        if self.project.track(&self.selected_track).is_none() {
            self.selected_track = self
                .project
                .tracks
                .first()
                .map(|t| t.id.clone())
                .unwrap_or_default();
        }
        self.playhead = self
            .playhead
            .clamp(0, self.project.duration().map(|d| d.0).unwrap_or(0).max(0));
    }
    fn commit(&mut self, project: Project, message: &str) {
        if project == self.project {
            return;
        }
        let old = self.snapshot();
        Self::push_history(&mut self.undo, old);
        self.redo.clear();
        if self.project.assets.iter().any(|(id, old)| {
            project
                .assets
                .get(id)
                .is_none_or(|new| old.path != new.path)
        }) {
            self.invalidate_preview(true);
        }
        self.project = project;
        self.changed();
        self.status = message.into();
    }
    pub fn edit(&mut self, edit: Edit) {
        match timeline::apply(&self.project, edit) {
            Ok(p) => self.commit(p, "Edited"),
            Err(e) => self.status = format!("Error: {e}"),
        }
    }
    pub fn undo(&mut self) {
        if let Some(old) = self.undo.pop() {
            let current = self.snapshot();
            Self::push_history(&mut self.redo, current);
            self.restore(old);
            self.status = "Undone".into();
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let current = self.snapshot();
            Self::push_history(&mut self.undo, current);
            self.restore(next);
            self.status = "Redone".into();
        }
    }
    pub fn select(&mut self, selection: Option<Selection>) {
        self.extra = None;
        self.selected = selection.filter(|s| {
            self.project
                .track(&s.track)
                .is_some_and(|t| t.clips.iter().any(|c| c.id == s.clip))
        });
        if let Some(s) = &self.selected {
            self.selected_track = s.track.clone();
        }
    }
    pub fn copy(&mut self) {
        if let Some(c) = self.selected_clip().cloned() {
            let kind = self
                .project
                .track(&self.selected.as_ref().unwrap().track)
                .unwrap()
                .kind;
            self.clipboard = Some(Clipboard { clip: c, kind });
            self.status = "Clip copied".into();
        }
    }
    pub fn cut(&mut self) {
        self.copy();
        self.delete_selected(false);
    }
    pub fn paste(&mut self) {
        let Some(mut copied) = self.clipboard.clone() else {
            return;
        };
        if !self.can_paste() {
            self.status = "Error: copied media is not in this document".into();
            return;
        }
        let Some(track) = self.project.track(&self.selected_track) else {
            self.status = "Error: select a destination track".into();
            return;
        };
        if track.kind != copied.kind {
            self.status = "Error: clipboard track kind is incompatible".into();
            return;
        }
        let track = track.id.clone();
        copied.clip.id = self.allocate("clip");
        copied.clip.start = Frame(self.playhead);
        let id = copied.clip.id.clone();
        let before = self.revision;
        self.edit(Edit::Insert {
            track: track.clone(),
            clip: copied.clip,
        });
        if self.revision != before {
            self.select(Some(Selection { track, clip: id }));
        }
    }
    pub fn append(&mut self, asset_id: AssetId) {
        if self.saving {
            self.status = "Error: cannot insert media while a project save is pending".into();
            return;
        }
        let destination = (|| -> Outcome<(String, Frame)> {
            let track = self
                .project
                .track(&self.selected_track)
                .ok_or("select a destination track")?;
            let mut start = Frame(0);
            for clip in &track.clips {
                start = start.max(clip.end().map_err(|e| e.to_string())?);
            }
            Ok((track.id.clone(), start))
        })();
        match destination {
            Ok((track, start)) => self.insert_asset_at(asset_id, track, start),
            Err(error) => self.status = format!("Error: {error}"),
        }
    }
    pub fn add_track(&mut self, kind: TrackKind) {
        let id = self.allocate("track");
        let n = self
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == kind)
            .count()
            + 1;
        let track = Track {
            id: id.clone(),
            name: format!("{}{n}", if kind == TrackKind::Video { "V" } else { "A" }),
            kind,
            muted: false,
            hidden: false,
            locked: false,
            clips: vec![],
        };
        let before = self.revision;
        self.edit(Edit::AddTrack {
            track,
            index: self.project.tracks.len(),
        });
        if self.revision != before {
            self.selected_track = id;
            self.selected = None;
            self.extra = None;
        }
    }
    pub fn split_selected(&mut self) {
        let Some(c) = self.selected_clip() else {
            return;
        };
        let clip = c.id.clone();
        let right_id = self.allocate("clip");
        self.edit(Edit::Split {
            clip,
            at: Frame(self.playhead),
            right_id,
        });
    }
    pub fn delete_selected(&mut self, ripple: bool) {
        if let Some(c) = self.selected_clip() {
            self.edit(Edit::Remove {
                clip: c.id.clone(),
                ripple,
            });
        }
    }
    pub fn set_effects(&mut self, effects: Effects) {
        if let Some(c) = self.selected_clip() {
            self.edit(Edit::SetEffects {
                clip: c.id.clone(),
                effects,
            });
        }
    }
    pub fn set_profile(&mut self, profile: Profile) {
        self.edit(Edit::SetProfile { profile });
    }
    pub fn set_base_dir(&mut self, base: PathBuf) {
        if !self.project.assets.is_empty()
            || self.project.tracks.iter().any(|t| !t.clips.is_empty())
            || self
                .project
                .subtitle_tracks
                .iter()
                .any(|t| !t.cues.is_empty())
        {
            self.status = "Error: project base can only change for an empty document".into();
            return;
        }
        if self.base_dir != base {
            self.invalidate_generation();
            self.base_dir = base;
            self.undo.clear();
            self.redo.clear();
            self.clipboard = None;
            self.pending_save = None;
            self.saving = false;
            self.changed();
            self.status = "Project base changed; history cleared".into();
        }
    }
    pub fn new_project(&mut self) {
        self.invalidate_generation();
        self.pending_save = None;
        self.saving = false;
        self.undo.clear();
        self.redo.clear();
        self.clipboard = None;
        self.project = Project::default();
        self.saved_project = self.project.clone();
        self.selected = None;
        self.extra = None;
        self.selected_track = "track-1".into();
        self.playhead = 0;
        self.document_path = None;
        self.missing.clear();
        self.invalidate_preview(true);
        self.changed();
        self.status = "New project".into();
    }
    pub fn seek(&mut self, frame: i64) {
        self.stop_playback();
        self.playhead = frame;
        self.clamp();
        if !self.has_valid_preview() {
            self.request_preview();
        }
    }
    pub fn import(&mut self, path: PathBuf) {
        if self.saving {
            self.status = "Error: cannot import while a project save is pending".into();
            return;
        }
        let key = import_key(&path, &self.base_dir);
        if !self.pending_imports.insert(key.clone()) {
            self.status = "Media import is already pending".into();
            return;
        }
        let ticket = self.ticket();
        if self.enqueue(
            ticket,
            Work::Import {
                path,
                base: self.base_dir.clone(),
                tools: self.tools.clone(),
                key: key.clone(),
                cancel: self.import_cancel.clone(),
            },
        ) {
            self.status = "Importing media".into();
        } else {
            self.pending_imports.remove(&key);
        }
    }
    /// Admit a local source without doing filesystem work on the caller thread.
    /// False means duplicate/rejected; callers report a batch's rejected count.
    pub fn import_external(&mut self, path: PathBuf) -> bool {
        if self.saving || self.tools.is_none() {
            self.status = "Cannot import: save pending or FFmpeg/ffprobe unavailable".into();
            return false;
        }
        let key = import_key(&path, &self.base_dir);
        if !self.pending_imports.insert(key.clone()) {
            self.status = "Media import is already pending".into();
            return false;
        }
        let ticket = self.ticket();
        if self.enqueue(
            ticket,
            Work::ImportExternal {
                path,
                base: self.base_dir.clone(),
                tools: self.tools.clone().unwrap(),
                key: key.clone(),
                cancel: self.import_cancel.clone(),
            },
        ) {
            self.status = "Importing media (outside sources are copied into the workspace)".into();
            true
        } else {
            self.pending_imports.remove(&key);
            false
        }
    }
    pub fn open(&mut self, path: PathBuf) {
        self.invalidate_generation();
        self.stop_playback();
        self.cancel_export();
        self.invalidate_preview(false);
        self.pending_save = None;
        self.saving = false;
        let ticket = self.ticket();
        if self.enqueue(ticket, Work::Open(path)) {
            self.status = "Opening project".into();
        }
    }
    pub fn save(&mut self, path: PathBuf) {
        if self.relinking() {
            self.status = "Error: cannot save while a source reconnect is pending".into();
            return;
        }
        if self.saving {
            self.status = "Error: a project save is already pending".into();
            return;
        }
        if !self.pending_imports.is_empty() || !self.pending_subtitles.is_empty() {
            self.status = "Error: cannot save while media imports are pending".into();
            return;
        }
        let ticket = self.ticket();
        if self.enqueue(
            ticket,
            Work::Save {
                path,
                project: self.project.clone(),
                base: self.base_dir.clone(),
            },
        ) {
            self.pending_save = Some(ticket);
            self.saving = true;
            self.status = "Saving new project (never overwrites)".into();
        }
    }
    /// Export a project snapshot without changing the active document or save state.
    pub fn export_mlt(&mut self, path: PathBuf) {
        let ticket = self.ticket();
        if self.enqueue(
            ticket,
            Work::ExportMlt {
                project: self.project.clone(),
                base: self.base_dir.clone(),
                path,
            },
        ) {
            self.status = "Exporting MLT project".into();
        }
    }
    pub fn export(&mut self, path: PathBuf) {
        self.export_with_settings(path, self.export_options.clone().into());
    }
    /// Export with the unchanged project geometry (legacy configured-export API).
    pub fn export_with_settings(&mut self, path: PathBuf, settings: ExportSettings) {
        self.export_with_resolution(path, settings, ExportResolution::Project);
    }
    /// Export an immutable geometry/settings snapshot with the explicitly selected encoder.
    /// Capability discovery belongs to the async UI service, not this enqueue path.
    pub fn export_with_resolution(
        &mut self,
        path: PathBuf,
        settings: ExportSettings,
        resolution: ExportResolution,
    ) {
        if self.relinking() {
            self.status = "Error: cannot export while a source reconnect is pending".into();
            return;
        }
        if self.exporting {
            self.status = "Error: an export is already running".into();
            return;
        }
        let Some(tools) = self.tools.clone() else {
            self.status = "Error: FFmpeg tools unavailable".into();
            return;
        };
        if let Err(error) = settings.validate() {
            self.status = format!("Error: invalid export settings: {error}");
            return;
        }
        let project = match render::timeline::project_for_export(&self.project, &resolution) {
            Ok(project) => project,
            Err(error) => {
                self.status = format!("Error: invalid export resolution: {error}");
                return;
            }
        };
        let description = format!("{} / {:?}", settings.encoder_name(), settings.quality);
        let preparing = format!("Preparing export ({description})");
        let id = self.ticket();
        let cancel = CancelToken::default();
        self.export_description = Some(description);
        self.jobs.push(JobRecord {
            id,
            destination: path.clone(),
            state: JobState::Preparing,
            progress: 0.0,
            message: preparing.clone(),
        });
        if self.jobs.len() > HISTORY_LIMIT {
            self.jobs.remove(0);
        }
        self.active_export = Some(id);
        self.export_cancel = Some(cancel.clone());
        self.exporting = true;
        self.export_progress = 0.0;
        if self.enqueue(
            id,
            Work::Export {
                path,
                project,
                base: self.base_dir.clone(),
                tools,
                settings,
                cancel,
            },
        ) {
            self.status = preparing;
        } else {
            self.finish_export(
                JobState::Failed,
                "Background queue is full or unavailable".into(),
            );
        }
    }
    fn update_job(&mut self, state: JobState, progress: f32, message: String) {
        if let Some(id) = self.active_export
            && let Some(j) = self.jobs.iter_mut().find(|j| j.id == id)
        {
            j.state = state;
            j.progress = progress;
            j.message = match &self.export_description {
                Some(description) => format!("{message} ({description})"),
                None => message,
            };
        }
    }
    fn finish_export(&mut self, state: JobState, message: String) {
        if state == JobState::Completed {
            self.export_progress = 1.0;
        }
        self.update_job(state, self.export_progress, message.clone());
        self.export_handle = None;
        self.export_cancel = None;
        self.active_export = None;
        self.export_description = None;
        self.exporting = false;
        self.status = message;
    }
    pub fn cancel_export(&mut self) {
        if let Some(c) = self.export_cancel.take() {
            c.cancel();
        }
        if let Some(h) = self.export_handle.take() {
            h.cancel.cancel();
        }
        if self.exporting {
            self.finish_export(JobState::Cancelled, "Export cancelled".into());
        }
    }
    pub(crate) fn audio_status(&self) -> AudioStatus {
        if !self.playing {
            return AudioStatus::Idle;
        }
        // The handle retains metadata across pause, even when no new frame arrives.
        match self
            .playback_handle
            .as_ref()
            .map(PlaybackHandle::last_snapshot)
        {
            Some(s) if s.status == PlaybackStatus::Playing => {
                if s.audio_available {
                    AudioStatus::Active
                } else {
                    AudioStatus::Unavailable
                }
            }
            _ => AudioStatus::Initializing,
        }
    }
    pub fn toggle_playback(&mut self) {
        // The session exists even while the worker is preparing its handle.
        if let Some(paused) = &self.playback_paused {
            paused.store(self.playing, Ordering::Release);
            self.playing = !self.playing;
            self.audio_available = self.audio_status() == AudioStatus::Active;
            self.status = if self.playing {
                "Resuming playback".into()
            } else {
                "Playback paused".into()
            };
            return;
        }
        if self.project.duration().map(|d| d.0 <= 0).unwrap_or(true) {
            self.status = "Error: timeline is empty".into();
            return;
        }
        let Some(tools) = self.tools.clone() else {
            self.status = "Error: FFmpeg tools unavailable".into();
            return;
        };
        self.invalidate_preview(false);
        self.playback_request = self.playback_request.wrapping_add(1);
        let cancel = CancelToken::default();
        self.playback_cancel = Some(cancel.clone());
        let paused = Arc::new(AtomicBool::new(false));
        self.playback_paused = Some(paused.clone());
        let ticket = self.ticket();
        let at = if self.playhead >= self.project.duration().unwrap().0 {
            Frame(0)
        } else {
            Frame(self.playhead)
        };
        if self.enqueue(
            ticket,
            Work::Playback {
                project: self.project.clone(),
                base: self.base_dir.clone(),
                tools,
                at,
                paused,
                request: self.playback_request,
                cancel,
            },
        ) {
            self.playing = true;
            self.status = "Starting playback".into();
        } else {
            self.stop_playback();
        }
    }
    pub fn stop_playback(&mut self) {
        self.playback_request = self.playback_request.wrapping_add(1);
        if let Some(c) = self.playback_cancel.take() {
            c.cancel();
        }
        if let Some(h) = self.playback_handle.take() {
            h.cancel();
        }
        if self.playback_paused.take().is_some() {
            self.status = "Playback stopped".into();
        }
        self.playing = false;
        self.audio_available = false;
    }
    pub fn poll(&mut self) {
        while let Ok(reply) = self.replies.try_recv() {
            self.accept_reply(reply);
        }
        let preview = self.preview_slot.0.lock().unwrap().completed.take();
        if let Some(r) = preview.filter(|r| {
            r.generation == self.generation.load(Ordering::Acquire)
                && r.revision == self.revision
                && r.request == self.request
        }) {
            match r.result {
                Ok(frame) => {
                    self.preview = Some(frame);
                    self.preview_revision = self.preview_revision.wrapping_add(1);
                }
                Err(e) => {
                    if let Some(identity) = self.preview_identity.take() {
                        identity.cancel.cancel();
                    }
                    self.status = format!("Error previewing: {e}");
                }
            }
        }
        let mut terminal = None;
        if let Some(h) = &self.export_handle {
            for _ in 0..256 {
                match h.events.try_recv() {
                    Ok(ExportEvent::Progress(p)) => {
                        if p.is_finite() {
                            self.export_progress = p.clamp(0.0, 1.0);
                        }
                    }
                    Ok(ExportEvent::Completed(p)) => {
                        terminal = Some((JobState::Completed, format!("Exported {}", p.display())));
                        break;
                    }
                    Ok(ExportEvent::Cancelled) => {
                        terminal = Some((JobState::Cancelled, "Export cancelled".into()));
                        break;
                    }
                    Ok(ExportEvent::Failed(e)) => {
                        terminal = Some((JobState::Failed, format!("Error exporting: {e}")));
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        terminal =
                            Some((JobState::Failed, "Error: export worker disconnected".into()));
                        break;
                    }
                }
            }
        }
        if let Some((state, message)) = terminal {
            self.finish_export(state, message);
        } else if self.export_handle.is_some() {
            self.update_job(JobState::Running, self.export_progress, "Exporting".into());
        }
        if let Some(h) = &mut self.playback_handle {
            // A terminal snapshot can race with pause. Keep the displayed frame frozen.
            let s = h.poll();
            if self.playing {
                self.playhead = s.position.0;
                self.audio_available = self.audio_status() == AudioStatus::Active;
                if let Some(f) = s.frame {
                    self.preview = Some(f.image);
                    self.preview_revision = self.preview_revision.wrapping_add(1);
                }
            }
            match s.status {
                PlaybackStatus::Starting | PlaybackStatus::Playing if !self.playing => {}
                PlaybackStatus::Starting => self.status = "Starting playback".into(),
                PlaybackStatus::Playing => {
                    self.status = if s.audio_available {
                        "Playing".into()
                    } else {
                        "Playing (video only: audio unavailable)".into()
                    }
                }
                PlaybackStatus::Ended => {
                    self.stop_playback();
                    self.status = "Playback ended".into();
                }
                PlaybackStatus::Cancelled => {
                    self.stop_playback();
                    self.status = "Playback cancelled".into();
                }
                PlaybackStatus::Failed(e) => {
                    self.stop_playback();
                    self.status = format!("Error playing: {e}");
                }
            }
        }
    }
    fn accept_reply(&mut self, r: Reply) {
        // Chapter terminals own their captured envelope before current-state
        // filtering; own stale terminals release state without touching status.
        if let Done::ExportChapters(result) = r.done {
            self.accept_chapters((r.generation, r.revision, r.ticket), result);
            return;
        }
        if r.generation != self.generation.load(Ordering::Acquire) {
            return;
        }
        let current = r.revision == self.revision;
        match r.done {
            Done::MissingSearch { base, result } => {
                self.accept_missing_search((r.generation, r.revision, r.ticket), base, result);
            }
            Done::Relink {
                asset,
                original,
                base,
                result,
            } => {
                self.accept_relink(
                    (r.generation, r.revision, r.ticket),
                    asset,
                    original,
                    base,
                    result,
                );
            }
            Done::ImportExternal { key, result } => {
                if !self.pending_imports.remove(&key)
                    || self.import_cancel.is_cancelled()
                    || self.saving
                {
                    return;
                }
                match result {
                    Ok(imported) => {
                        if self
                            .project
                            .assets
                            .values()
                            .any(|a| a.path == imported.asset.path)
                        {
                            self.status = "Media already imported".into();
                            return;
                        }
                        let id = AssetId::new(self.allocate("asset")).unwrap();
                        let mut p = self.project.clone();
                        p.assets.insert(id, imported.asset);
                        match timeline::validate(&p) {
                            Ok(()) => {
                                self.commit(p, "Imported media");
                                if let Some(copy) = imported.copy {
                                    copy.retain();
                                }
                            }
                            Err(e) => self.status = format!("Error importing: {e}"),
                        }
                    }
                    Err(e) => self.status = format!("Error importing: {e}"),
                }
            }
            Done::Import { key, result } => {
                self.pending_imports.remove(&key);
                match result {
                    Ok(asset) => {
                        if self.project.assets.values().any(|a| a.path == asset.path) {
                            self.status = "Media already imported".into();
                            return;
                        }
                        let id = AssetId::new(self.allocate("asset")).unwrap();
                        let mut p = self.project.clone();
                        p.assets.insert(id, asset);
                        match timeline::validate(&p) {
                            Ok(()) => self.commit(p, "Imported media"),
                            Err(e) => self.status = format!("Error importing: {e}"),
                        }
                    }
                    Err(e) => self.status = format!("Error importing: {e}"),
                }
            }
            Done::ImportSubtitles { target, result } => {
                self.pending_subtitles.remove(&r.ticket);
                if !current
                    || self.saving
                    || self
                        .project
                        .subtitle_tracks
                        .iter()
                        .find(|t| t.id == target.id)
                        != Some(&target)
                {
                    self.status = "Subtitle import is obsolete; document or target changed".into();
                    return;
                }
                match result {
                    Ok((mut cues, warnings)) => {
                        for cue in &mut cues {
                            cue.id = self.allocate("subtitle");
                        }
                        let before = self.revision;
                        self.edit(Edit::ImportSubtitles {
                            track: target.id,
                            cues,
                        });
                        if self.revision != before {
                            self.status = if warnings.is_empty() {
                                "Imported subtitles".into()
                            } else {
                                format!("Imported subtitles: {}", warnings.join("; "))
                            };
                        }
                    }
                    Err(e) => self.status = format!("Error importing subtitles: {e}"),
                }
            }
            Done::ExportSubtitles(result) if current => {
                self.status = match result {
                    Ok(path) => format!("Exported subtitles {}", path.display()),
                    Err(e) => format!("Error exporting subtitles: {e}"),
                };
            }
            Done::ExportMlt(result) if current => {
                self.status = match result {
                    Ok(path) => format!("Exported MLT project {}", path.display()),
                    Err(e) => format!("Error exporting MLT project: {e}"),
                };
            }
            Done::Open(result) if current => match result {
                Ok(opened) => {
                    self.invalidate_generation();
                    self.undo.clear();
                    self.redo.clear();
                    self.clipboard = None;
                    self.project = opened.project;
                    self.saved_project = self.project.clone();
                    self.base_dir = opened.base;
                    self.document_path = Some(opened.path);
                    self.missing = opened.missing;
                    self.selected = None;
                    self.extra = None;
                    self.selected_track = self
                        .project
                        .tracks
                        .first()
                        .map(|t| t.id.clone())
                        .unwrap_or_default();
                    self.playhead = 0;
                    self.invalidate_preview(true);
                    self.changed();
                    self.status = if self.missing.is_empty() {
                        "Project opened".into()
                    } else {
                        format!("Project opened: {} missing media files", self.missing.len())
                    };
                }
                Err(e) => self.status = format!("Error opening: {e}"),
            },
            Done::Save(result) if self.pending_save == Some(r.ticket) => {
                self.pending_save = None;
                self.saving = false;
                if !current {
                    self.status = "Save result is obsolete; current changes remain unsaved".into();
                    return;
                }
                match result {
                    Ok(saved) => {
                        let cross_base = self.base_dir != saved.base;
                        if self.project.assets.iter().any(|(id, old)| {
                            saved
                                .project
                                .assets
                                .get(id)
                                .is_none_or(|new| old.path != new.path)
                        }) {
                            self.invalidate_preview(true);
                        }
                        self.project = saved.project;
                        self.missing = saved.missing;
                        self.saved_project = self.project.clone();
                        self.base_dir = saved.base;
                        self.document_path = Some(saved.path);
                        if cross_base {
                            self.undo.clear();
                            self.redo.clear();
                            self.clipboard = None;
                            self.invalidate_generation();
                        }
                        self.dirty = false;
                        self.request_preview();
                        self.status = if cross_base {
                            "Project saved in a different base; history and clipboard cleared"
                                .into()
                        } else {
                            "Project saved".into()
                        };
                    }
                    Err(e) => self.status = format!("Error saving: {e}"),
                }
            }
            Done::Export { cancel, result } => {
                // Explicit UI cancellation clears active_export before a late reply.
                // The shared token can also be cancelled by a renderer handle's
                // Drop after a fast terminal event; a current owning reply must
                // still settle Preparing rather than silently abandoning it.
                if self.active_export != Some(r.ticket) || !current {
                    cancel.cancel();
                    if let Ok(h) = result {
                        h.cancel.cancel();
                    }
                    return;
                }
                match result {
                    Ok(h) => {
                        self.export_handle = Some(h);
                        self.update_job(JobState::Running, 0.0, "Exporting".into());
                        self.status = "Exporting".into();
                    }
                    Err(e) => self.finish_export(JobState::Failed, format!("Error exporting: {e}")),
                }
            }
            Done::Playback {
                request,
                cancel,
                result,
            } => {
                if request != self.playback_request || cancel.is_cancelled() || !current {
                    if let Ok(h) = result {
                        h.cancel();
                    }
                    return;
                }
                match result {
                    Ok(h) => {
                        self.playback_handle = Some(h);
                    }
                    Err(e) => {
                        self.stop_playback();
                        self.status = format!("Error playing: {e}");
                    }
                }
            }
            _ => {}
        }
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.stop_playback();
        self.cancel_export();
        self.shutdown.cancel();
        self.invalidate_generation();
        self.invalidate_preview(false);
        self.preview_slot.0.lock().unwrap().stop = true;
        self.preview_slot.1.notify_one();
        self.sender.take();
    }
}

#[cfg(test)]
#[path = "tests/configured_export.rs"]
mod configured_export_tests;
#[cfg(test)]
#[path = "tests/import_cancellation.rs"]
mod import_cancellation;
#[cfg(test)]
mod tests;
