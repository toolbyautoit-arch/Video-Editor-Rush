use super::*;

impl Clipboard {
    pub(super) fn message(&self, verb: &str) -> String {
        match self.clips.len() {
            1 => format!("Clip {verb}"),
            n => format!("{n} clips {verb}"),
        }
    }
}

impl Studio {
    pub fn selection_count(&self) -> usize {
        self.selected
            .as_ref()
            .map_or(0, |_| 1 + self.additional_clips.len())
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|s| s.clip == id || self.additional_clips.contains(id))
    }

    pub(super) fn single_selected_clip(&self) -> Option<&Clip> {
        if self.additional_clips.is_empty() {
            self.selected_clip()
        } else {
            None
        }
    }

    /// Ctrl-click toggles one member. Starting a different track replaces the group.
    pub fn toggle_selection(&mut self, target: Selection) {
        let Some(primary) = &self.selected else {
            return self.select(Some(target));
        };
        if primary.track != target.track {
            return self.select(Some(target));
        }
        let Some(track) = self.project.track(&target.track) else {
            return;
        };
        if !track.clips.iter().any(|c| c.id == target.clip) {
            return;
        }
        self.selected_track.clone_from(&target.track);
        if primary.clip == target.clip {
            self.promote_remaining(&target.track);
        } else if !self.additional_clips.remove(&target.clip) {
            self.additional_clips.insert(primary.clip.clone());
            self.selected = Some(target);
        }
    }

    /// Shift-click replaces the range but keeps the same primary for repeated clicks.
    pub fn select_range(&mut self, target: Selection) {
        let Some(anchor) = self
            .selected
            .as_ref()
            .filter(|s| s.track == target.track)
            .and_then(|_| self.selected_clip())
        else {
            return self.select(Some(target));
        };
        let track = self.project.track(&target.track).unwrap();
        let Some(end) = track.clips.iter().find(|c| c.id == target.clip) else {
            return;
        };
        // Valid clips have distinct start times, even across a crossfade. Project
        // storage order and which part of the track is on screen are irrelevant.
        let range = anchor.start.min(end.start)..=anchor.start.max(end.start);
        self.additional_clips = track
            .clips
            .iter()
            .filter(|c| c.id != anchor.id && range.contains(&c.start))
            .map(|c| c.id.clone())
            .collect();
        self.selected_track = target.track;
    }

    fn promote_remaining(&mut self, track: &str) {
        let next = self.project.track(track).and_then(|t| {
            t.clips
                .iter()
                .filter(|c| self.additional_clips.contains(&c.id))
                .min_by_key(|c| c.start)
        });
        self.selected = next.map(|c| Selection {
            track: track.into(),
            clip: self.additional_clips.take(&c.id).unwrap(),
        });
        if self.selected.is_none() {
            self.additional_clips.clear();
        }
    }

    pub(super) fn clamp_clips(&mut self) {
        let Some(primary) = &mut self.selected else {
            self.additional_clips.clear();
            return;
        };
        if let Some((track, _)) = self.project.find_clip(&primary.clip) {
            if self.selected_track == primary.track && track.id != primary.track {
                self.selected_track.clone_from(&track.id);
            }
            primary.track.clone_from(&track.id);
        } else {
            let track = primary.track.clone();
            self.promote_remaining(&track);
        }
        if !self.additional_clips.is_empty()
            && let Some(primary) = &self.selected
        {
            let track = self.project.track(&primary.track).unwrap();
            let ids: HashSet<_> = track.clips.iter().map(|c| c.id.as_str()).collect();
            self.additional_clips
                .retain(|id| ids.contains(id.as_str()) && *id != primary.clip);
        }
    }

    pub fn can_cut(&self) -> bool {
        !self.saving
            && self
                .selected
                .as_ref()
                .and_then(|s| self.project.track(&s.track))
                .is_some_and(|track| !track.locked)
            && !self
                .project
                .transitions
                .iter()
                .any(|t| self.is_selected(&t.left_clip) || self.is_selected(&t.right_clip))
    }

    pub(super) fn selected_clips(&self) -> Option<Clipboard> {
        let track = self.project.track(&self.selected.as_ref()?.track)?;
        let mut selected: Vec<_> = track
            .clips
            .iter()
            .filter(|c| self.is_selected(&c.id))
            .collect();
        if selected.len() != self.selection_count() {
            return None;
        }
        selected.sort_unstable_by_key(|c| c.start);
        Some(Clipboard {
            clips: selected.into_iter().cloned().collect(),
            kind: track.kind,
        })
    }
}
