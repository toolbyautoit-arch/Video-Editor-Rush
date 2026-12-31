//! A split preserves both source time and the effects clock. A ripple can also
//! keep the current picture when the playhead follows the surviving material.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Cut {
    Unchanged,
    Speed,
    Remove,
    Other,
}

impl Cut {
    pub(super) fn for_edit(edit: &Edit) -> Self {
        match edit {
            Edit::Split { .. } | Edit::DetachAudio { .. } | Edit::DetachAudioToTrack { .. } => {
                Self::Unchanged
            }
            Edit::SetSpeed { .. } => Self::Speed,
            Edit::Remove { .. } | Edit::RippleDeleteClips { .. } | Edit::LiftClips { .. } => {
                Self::Remove
            }
            _ => Self::Other,
        }
    }
}

pub(super) struct Picture {
    target: Frame,
    duration: Frame,
    pending: bool,
}

// Remove changes only membership and start times. Every visible layer has to
// survive at the same local frame. A different overlay or caption needs a render.
fn surviving_layers(project: &Project, at: Frame) -> impl Iterator<Item = (&str, i64)> {
    project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && !t.hidden)
        .flat_map(|t| &t.clips)
        .filter(move |c| c.start <= at && c.end().is_ok_and(|end| at < end))
        .map(move |c| (c.id.as_str(), at.0 - c.start.0))
}

impl Studio {
    pub(super) fn cut_picture(&self, next: &Project, playhead: i64, cut: Cut) -> Option<Picture> {
        if self.preroll.is_none() || matches!(cut, Cut::Other) || !self.missing.is_empty() {
            return None;
        }
        let duration = next.duration().ok().filter(|d| d.0 > 0)?;
        let previous = self.project.duration().ok().filter(|d| d.0 > 0)?;
        let from = Frame(self.playhead.clamp(0, previous.0 - 1));
        let target = Frame(playhead.clamp(0, duration.0 - 1));
        let same = match cut {
            Cut::Unchanged => from == target,
            // A speed change does not affect a clip's first picture. Ripple
            // can change which subsequent clips are visible at the playhead.
            Cut::Speed => {
                from == target
                    && self.project.transitions.is_empty()
                    && surviving_layers(&self.project, from).eq(surviving_layers(next, target))
                    && surviving_layers(&self.project, from).all(|(id, local)| {
                        local == 0
                            || self.project.find_clip(id).map(|(_, c)| c.speed)
                                == next.find_clip(id).map(|(_, c)| c.speed)
                    })
            }
            Cut::Remove => {
                self.project.transitions.is_empty()
                    && (from == target
                        || self
                            .project
                            .subtitle_tracks
                            .iter()
                            .all(|t| t.hidden || t.cues.is_empty()))
                    && surviving_layers(&self.project, from).eq(surviving_layers(next, target))
            }
            Cut::Other => false,
        };
        if !same {
            return None;
        }
        let (generation, revision) = self.gesture_stamp();
        let pending = self.preview_pending();
        if let Some(identity) = &self.preview_identity {
            if identity.generation != generation
                || identity.revision != revision
                || identity.request != self.request
                || identity.frame != from
                || identity.base != self.base_dir
                || !self.has_valid_preview(identity)
            {
                return None;
            }
        } else if pending {
            return None;
        }
        if !pending
            && (self.preview.is_none()
                || self.preview_snapshot != Some((generation, revision, from)))
        {
            return None;
        }
        Some(Picture {
            target,
            duration,
            pending,
        })
    }

    pub(super) fn keep_cut_picture(&mut self, picture: Picture) {
        let Picture {
            target,
            duration,
            pending,
        } = picture;
        self.playhead = self.playhead.clamp(0, duration.0);
        let (generation, revision) = self.gesture_stamp();
        // Only the one proven request can cross this revision. All subsequent
        // requests and playback preparation must use the newly edited graph.
        let (worker_revision, cancel) = if pending {
            let old = self
                .preview_identity
                .take()
                .expect("confirmed pending picture");
            (old.worker_revision, old.cancel)
        } else {
            self.invalidate_preview(false);
            self.preview_snapshot = Some((generation, revision, target));
            self.preview_revision = self.preview_revision.wrapping_add(1);
            self.reused_picture = Some(self.preview_revision);
            (revision, CancelToken::default())
        };
        self.preview_identity = Some(PreviewIdentity {
            generation,
            revision,
            worker_revision,
            request: self.request,
            frame: target,
            cancel,
            project: Arc::new(self.project.clone()),
            duration,
            base: self.base_dir.clone(),
        });
    }

    pub(crate) fn reused_preview_pixels(&self) -> bool {
        self.reused_picture == Some(self.preview_revision)
    }

    pub(crate) fn preview_stamp(&self) -> Option<(u64, u64)> {
        self.preview_snapshot
            .map(|(generation, revision, _)| (generation, revision))
    }
}
