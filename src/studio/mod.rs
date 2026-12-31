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
mod cut_preview;
use chapters::PendingChapters;
use cut_preview::Cut;
mod extras;
mod managed_import;
mod media_bins;
mod missing_search;
pub use missing_search::MissingSearchReport;
use missing_search::PendingSearch;
mod prewarm;
mod relink;
use relink::PendingRelink;
mod selection;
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
    cut: Cut,
    project: Project,
    missing: Vec<PathBuf>,
    selected: Option<Selection>,
    additional_clips: HashSet<String>,
    extra: Option<ExtraSelection>,
    selected_track: String,
    playhead: i64,
}
#[derive(Clone)]
struct Clipboard {
    clips: Vec<Clip>,
    kind: TrackKind,
}

// Retained across pending -> active -> successful publication/acceptance. The
// shared token and terminal error check make this more than a playhead cache.
#[derive(Clone)]
struct PreviewIdentity {
    generation: u64,
    revision: u64,
    // A split can keep an in-flight decode for exactly the same picture.
    worker_revision: u64,
    request: u64,
    frame: Frame,
    cancel: CancelToken,
    // Scrub requests can share the immutable document, never the token.
    project: Arc<Project>,
    duration: Frame,
    base: PathBuf,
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
    // The primary clip anchors Shift-click. Other selected IDs share its track.
    additional_clips: HashSet<String>,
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
    // The retained picture can predate an edit even after its request is cancelled.
    preview_snapshot: Option<(u64, u64, Frame)>,
    reused_picture: Option<u64>,
    preroll: Option<prewarm::Preroll>,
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
            additional_clips: HashSet::new(),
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
            preview_snapshot: None,
            reused_picture: None,
            preroll: None,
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
        self.clipboard.as_ref().is_some_and(|c| {
            !c.clips.is_empty()
                && c.clips
                    .iter()
                    .all(|clip| self.project.assets.contains_key(&clip.asset_id))
        })
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            cut: Cut::Other,
            project: self.project.clone(),
            missing: self.missing.clone(),
            selected: self.selected.clone(),
            additional_clips: self.additional_clips.clone(),
            extra: self.extra.clone(),
            selected_track: self.selected_track.clone(),
            playhead: self.playhead,
        }
    }
    fn restore(&mut self, s: Snapshot) {
        let media_cut = !matches!(s.cut, Cut::Other)
            && self.project.assets == s.project.assets
            && self.missing.is_empty()
            && s.missing.is_empty()
            && self.preroll.is_some();
        let picture = if media_cut {
            self.cut_picture(&s.project, s.playhead, s.cut)
        } else {
            None
        };
        self.project = s.project;
        self.missing = s.missing;
        if !media_cut {
            self.invalidate_preview(true);
        }
        self.selected = s.selected;
        self.additional_clips = s.additional_clips;
        self.extra = s.extra;
        self.selected_track = s.selected_track;
        self.playhead = s.playhead;
        self.finish_edit(picture);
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
        self.allocate_reserved(kind)
    }
    // Reserve all existing identifiers once before allocating an entire group.
    fn allocate_reserved(&mut self, kind: &str) -> String {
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
            // Save/export, relink and other admitted I/O take priority over speculation.
            self.cancel_preroll();
            true
        } else {
            self.status = "Error: background queue is full or unavailable".into();
            false
        }
    }
    fn invalidate_preview(&mut self, clear: bool) {
        self.cancel_preroll();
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
            self.preview_snapshot = None;
            self.preview_revision = self.preview_revision.wrapping_add(1);
        }
    }
    fn request_preview(&mut self) {
        self.schedule_preview(true);
    }
    fn schedule_preview(&mut self, force: bool) {
        let generation = self.generation.load(Ordering::Acquire);
        let previous = self.preview_identity.as_ref().filter(|p| {
            !force
                && p.generation == generation
                && p.revision == self.revision
                && p.request == self.request
                && p.base == self.base_dir
        });
        let Some(duration) = previous
            .map(|p| p.duration)
            .or_else(|| self.project.duration().ok())
        else {
            self.playhead = 0;
            self.invalidate_preview(false);
            return;
        };
        if duration.0 <= 0 {
            self.playhead = 0;
            self.invalidate_preview(true);
            return;
        }
        self.playhead = self.playhead.clamp(0, duration.0);
        let frame = Frame(self.playhead.min(duration.0 - 1));
        if let Some(identity) = previous
            && identity.frame == frame
            && self.has_valid_preview(identity)
        {
            return;
        }
        let project = previous.map(|p| p.project.clone());
        self.invalidate_preview(false);
        let Some(tools) = self.tools.clone() else {
            return;
        };
        let job = PreviewJob {
            generation,
            revision: self.revision,
            request: self.request,
            project: project.unwrap_or_else(|| Arc::new(self.project.clone())),
            base: self.base_dir.clone(),
            tools,
            frame,
            cancel: CancelToken::default(),
        };
        self.preview_identity = Some(PreviewIdentity {
            generation: job.generation,
            revision: job.revision,
            worker_revision: job.revision,
            request: job.request,
            frame: job.frame,
            cancel: job.cancel.clone(),
            project: job.project.clone(),
            duration,
            base: job.base.clone(),
        });
        let mut slot = self.preview_slot.0.lock().unwrap();
        slot.enqueue(job, self.preroll.is_some());
        if self.exporting {
            slot.pause_fill();
        }
        drop(slot);
        self.preview_slot.1.notify_one();
    }
    /// Include results published between the UI's poll and its repaint decision.
    pub(crate) fn preview_pending(&self) -> bool {
        let slot = self.preview_slot.0.lock().unwrap();
        !slot.stop
            && (slot.pending.is_some()
                || slot.active.as_ref().is_some_and(|c| !c.is_cancelled())
                || slot.completed.is_some())
    }
    fn has_valid_preview(&self, identity: &PreviewIdentity) -> bool {
        // Synchronize with the worker's active -> completed transition so an
        // unpolled failure permits retry, while success keeps its identity.
        let slot = self.preview_slot.0.lock().unwrap();
        !identity.cancel.is_cancelled()
            && !slot.stop
            && !slot.completed.as_ref().is_some_and(|r| {
                r.generation == identity.generation
                    && r.revision == identity.worker_revision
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
        self.advance_revision();
        self.request_preview();
    }
    fn advance_revision(&mut self) {
        self.pending_chapters = None;
        self.cancel_relink();
        self.stop_playback();
        self.cancel_export();
        self.revision = self.revision.wrapping_add(1);
        self.revision_clock.store(self.revision, Ordering::Release);
        self.remember_ids();
        self.clamp_selection();
        self.dirty = self.project != self.saved_project;
    }
    fn clamp_selection(&mut self) {
        self.clamp_extra();
        self.clamp_clips();
        if self.project.track(&self.selected_track).is_none() {
            self.selected_track = self
                .project
                .tracks
                .first()
                .map(|t| t.id.clone())
                .unwrap_or_default();
        }
    }
    fn commit(&mut self, project: Project, message: &str) {
        self.commit_at(project, message, self.playhead, Cut::Other);
    }
    fn commit_at(&mut self, project: Project, message: &str, playhead: i64, cut: Cut) {
        if project == self.project {
            return;
        }
        let picture = self.cut_picture(&project, playhead, cut);
        let old = Snapshot {
            cut,
            ..self.snapshot()
        };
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
        self.playhead = playhead;
        self.finish_edit(picture);
        self.status = message.into();
    }
    fn finish_edit(&mut self, picture: Option<cut_preview::Picture>) {
        self.advance_revision();
        if let Some(picture) = picture {
            self.keep_cut_picture(picture);
        } else {
            self.request_preview();
        }
    }
    pub fn edit(&mut self, edit: Edit) {
        self.edit_at_playhead(edit, self.playhead);
    }
    fn edit_at_playhead(&mut self, edit: Edit, playhead: i64) {
        let cut = Cut::for_edit(&edit);
        let speed = matches!(edit, Edit::SetSpeed { .. });
        match timeline::apply(&self.project, edit) {
            Ok(p) => {
                let before = self.revision;
                self.commit_at(p, "Edited", playhead, cut);
                if speed && before != self.revision {
                    self.expect_seek();
                }
            }
            Err(e) => self.status = format!("Error: {e}"),
        }
    }
    pub fn undo(&mut self) {
        if let Some(old) = self.undo.pop() {
            let current = Snapshot {
                cut: old.cut,
                ..self.snapshot()
            };
            Self::push_history(&mut self.redo, current);
            self.restore(old);
            self.status = "Undone".into();
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let current = Snapshot {
                cut: next.cut,
                ..self.snapshot()
            };
            Self::push_history(&mut self.undo, current);
            self.restore(next);
            self.status = "Redone".into();
        }
    }
    pub fn select(&mut self, selection: Option<Selection>) {
        self.extra = None;
        self.additional_clips.clear();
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
        if let Some(copied) = self.selected_clips() {
            self.status = copied.message("copied");
            self.clipboard = Some(copied);
        } else {
            self.status = "Error: select a timeline clip to copy".into();
        }
    }
    pub fn cut(&mut self) {
        if !self.can_cut() {
            self.status =
                "Error: cut requires unlocked clips without transitions and no pending save".into();
            return;
        }
        let Some(copied) = self.selected_clips() else {
            self.status = "Error: select timeline clips to cut".into();
            return;
        };
        let before = self.revision;
        self.delete_selected(true);
        if before != self.revision {
            self.status = copied.message("cut");
            self.clipboard = Some(copied);
        }
    }
    pub fn paste(&mut self) {
        self.paste_to_track(self.selected_track.clone());
    }
    // Keep the current track intact until commit captures it for Undo.
    pub(crate) fn paste_to_track(&mut self, destination: String) {
        let Some(copied) = &self.clipboard else {
            self.status = "Error: clipboard is empty; copy or cut a timeline clip first".into();
            return;
        };
        if self.saving {
            self.status = "Error: wait for the project save to finish before pasting".into();
            return;
        }
        if !self.can_paste() {
            self.status = "Error: copied media is not in this document; copy another clip".into();
            return;
        }
        let Some(track) = self.project.track(&destination) else {
            self.status = "Error: select a destination track".into();
            return;
        };
        if track.locked {
            self.status = "Error: destination track is locked; unlock it before pasting".into();
            return;
        }
        if track.kind != copied.kind {
            self.status =
                "Error: clipboard track kind is incompatible; select a matching track".into();
            return;
        }
        let at = Frame(self.playhead);
        let needs_split = track
            .clips
            .iter()
            .any(|clip| clip.start < at && clip.end().is_ok_and(|end| at < end));
        let mut copied = copied.clone();
        self.remember_ids();
        for clip in &mut copied.clips {
            clip.id = self.allocate_reserved("clip");
        }
        let primary = copied.clips[0].id.clone();
        let others = copied.clips.iter().skip(1).map(|c| c.id.clone()).collect();
        let split_id = needs_split.then(|| self.allocate_reserved("clip"));
        let message = copied.message("pasted");
        let before = self.revision;
        self.edit(Edit::PasteClips {
            track: destination.clone(),
            at,
            clips: copied.clips,
            source_kind: copied.kind,
            split_id,
        });
        if self.revision != before {
            self.select(Some(Selection {
                track: destination,
                clip: primary,
            }));
            self.additional_clips = others;
            self.status = message;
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
            self.select(None);
        }
    }
    pub fn split_selected(&mut self) {
        let Some(c) = self.single_selected_clip() else {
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
        if self.saving || (!ripple && !self.additional_clips.is_empty()) {
            return;
        }
        let Some(selected) = &self.selected else {
            return;
        };
        let Some(track) = self.project.track(&selected.track) else {
            return;
        };
        // Each removed interval contributes only its portion before the original
        // playhead. A head inside the deletion lands exactly on its new join.
        let mut playhead = self.playhead;
        let mut clips = Vec::with_capacity(self.selection_count());
        for clip in track.clips.iter().filter(|c| self.is_selected(&c.id)) {
            clips.push(clip.id.clone());
            if ripple
                && clip.start.0 < self.playhead
                && let Ok(end) = clip.end()
            {
                playhead = playhead.saturating_sub(self.playhead.min(end.0) - clip.start.0);
            }
        }
        if clips.len() != self.selection_count() {
            return;
        }
        let edit = if clips.len() == 1 {
            Edit::Remove {
                clip: clips.pop().unwrap(),
                ripple,
            }
        } else {
            Edit::RippleDeleteClips {
                track: selected.track.clone(),
                clips,
            }
        };
        self.edit_at_playhead(edit, playhead);
    }
    pub fn set_effects(&mut self, effects: Effects) {
        if let Some(c) = self.single_selected_clip() {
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
        self.select(None);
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
        self.schedule_preview(false);
        self.expect_seek();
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
            self.preview_slot.0.lock().unwrap().pause_fill();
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
            if self.playing {
                // A still requested by Pause must never replace a resumed image.
                if self.preview_identity.is_some() {
                    self.invalidate_preview(false);
                }
                self.preview_slot.0.lock().unwrap().pause_fill();
            } else {
                let (generation, revision) = self.gesture_stamp();
                let target = self.project.duration().ok().and_then(|duration| {
                    (duration.0 > 0).then(|| Frame(self.playhead.clamp(0, duration.0 - 1)))
                });
                if self.preview.is_none()
                    || !target.is_some_and(|frame| {
                        self.preview_snapshot == Some((generation, revision, frame))
                    })
                {
                    // Play can cancel a seek or an edited still. Pausing before
                    // its first image restores the current picture and position.
                    self.schedule_preview(false);
                }
            }
            return;
        }
        if self.promote_preroll() {
            self.preview_slot.0.lock().unwrap().pause_fill();
            return;
        }
        let Some(duration) = self.project.duration().ok().filter(|d| d.0 > 0) else {
            self.status = "Error: timeline is empty".into();
            return;
        };
        let Some(tools) = self.tools.clone() else {
            self.status = "Error: FFmpeg tools unavailable".into();
            return;
        };
        let request = self.playback_request.wrapping_add(1);
        let cancel = CancelToken::default();
        let paused = Arc::new(AtomicBool::new(false));
        let ticket = self.ticket();
        let at = if self.playhead >= duration.0 {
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
                paused: paused.clone(),
                request,
                cancel: cancel.clone(),
            },
        ) {
            // Only an admitted start takes ownership of the monitor.
            self.invalidate_preview(false);
            self.preview_slot.0.lock().unwrap().pause_fill();
            self.playhead = at.0;
            self.playback_request = request;
            self.playback_cancel = Some(cancel);
            self.playback_paused = Some(paused);
            self.playing = true;
            self.status = "Starting playback".into();
        }
    }
    pub fn stop_playback(&mut self) {
        self.cancel_preroll();
        self.playback_request = self.playback_request.wrapping_add(1);
        if let Some(paused) = self.playback_paused.take() {
            // The worker may already be running while its handle is in transit.
            paused.store(true, Ordering::Release);
            self.status = "Playback stopped".into();
        }
        if let Some(c) = self.playback_cancel.take() {
            c.cancel();
        }
        if let Some(h) = self.playback_handle.take() {
            h.cancel();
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
                && r.request == self.request
                && self.preview_identity.as_ref().is_some_and(|identity| {
                    identity.request == r.request
                        && identity.revision == self.revision
                        && identity.worker_revision == r.revision
                        && !identity.cancel.is_cancelled()
                })
        }) {
            match r.result {
                Ok(frame) => {
                    self.preview = Some(frame);
                    self.preview_snapshot = self
                        .preview_identity
                        .as_ref()
                        .map(|identity| (r.generation, identity.revision, identity.frame));
                    self.preview_revision = self.preview_revision.wrapping_add(1);
                    self.prepare_seek();
                }
                Err(e) => {
                    if let Some(identity) = self.preview_identity.take() {
                        identity.cancel.cancel();
                    }
                    // A failed refresh at the same position must not make the
                    // last good picture eligible for reuse by the next split.
                    if self.preview_stamp() == Some(self.gesture_stamp()) {
                        self.preview_snapshot = None;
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
            let s = if self.playing {
                h.poll()
            } else {
                h.poll_paused()
            };
            if self.playing {
                self.playhead = s.position.0;
                self.audio_available = self.audio_status() == AudioStatus::Active;
                if let Some(f) = s.frame {
                    self.preview = Some(f.image);
                    let (generation, revision) = self.gesture_stamp();
                    self.preview_snapshot = Some((generation, revision, f.index));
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
                    self.select(None);
                    self.selected_track = self
                        .project
                        .tracks
                        .first()
                        .map(|t| t.id.clone())
                        .unwrap_or_default();
                    self.playhead = 0;
                    self.invalidate_preview(true);
                    self.changed();
                    // Treat the initial still like a released seek. Only opted-in
                    // clients prepare playback, after the preview succeeds.
                    self.expect_seek();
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
                        // Same-base saves can normalize paths (./clip.mp4 -> clip.mp4).
                        // Playback owns the displayed frame even while paused or starting.
                        let refresh_preview = cross_base || self.playback_paused.is_none();
                        if refresh_preview
                            && self.project.assets.iter().any(|(id, old)| {
                                saved
                                    .project
                                    .assets
                                    .get(id)
                                    .is_none_or(|new| old.path != new.path)
                            })
                        {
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
                        if refresh_preview {
                            self.request_preview();
                        }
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

#[test]
fn preview_repaint_covers_active_and_unpolled_work_only() {
    let mut studio = Studio::new(None, ".".into());
    assert!(!studio.preview_pending());
    let cancel = CancelToken::default();
    studio.preview_slot.0.lock().unwrap().active = Some(cancel.clone());
    assert!(studio.preview_pending());
    cancel.cancel();
    assert!(!studio.preview_pending());
    // A result published after poll must still trigger the next pass.
    studio.preview_slot.0.lock().unwrap().completed = Some(PreviewReply {
        generation: 0,
        revision: 0,
        request: 0,
        result: Err("obsolete".into()),
    });
    assert!(studio.preview_pending());
    studio.poll();
    assert!(!studio.preview_pending());
}

#[cfg(test)]
#[path = "tests/configured_export.rs"]
mod configured_export_tests;
#[cfg(test)]
#[path = "tests/import_cancellation.rs"]
mod import_cancellation;
#[cfg(test)]
mod tests;
