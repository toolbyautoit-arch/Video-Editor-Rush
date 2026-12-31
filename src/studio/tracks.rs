use super::*;

/// Placement in the reversed visual timeline, not storage order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackPlacement {
    Above,
    Below,
}

impl Studio {
    /// Insert next to the current stable anchor ID, independently of selection.
    pub fn insert_track_relative(
        &mut self,
        anchor: &str,
        kind: TrackKind,
        placement: TrackPlacement,
    ) {
        let Some(anchor_index) = self
            .project
            .tracks
            .iter()
            .position(|track| track.id == anchor)
        else {
            self.status = format!(
                "Error: {}",
                timeline::Error::NotFound(format!("track {anchor}"))
            );
            return;
        };
        // Timeline rows are displayed in reverse storage order.
        let index = anchor_index + usize::from(placement == TrackPlacement::Above);
        let id = self.allocate("track");
        let n = self
            .project
            .tracks
            .iter()
            .filter(|track| track.kind == kind)
            .count()
            + 1;
        let track = Track::new(
            id.clone(),
            format!("{}{n}", if kind == TrackKind::Video { "V" } else { "A" }),
            kind,
        );
        let before = self.revision;
        self.edit(Edit::AddTrack { track, index });
        if self.revision != before {
            self.selected_track = id;
            self.select(None);
        }
    }

    /// Remove timeline contents atomically; assets and source files are retained.
    pub fn remove_track_with_contents(&mut self, track: &str) {
        self.edit(Edit::RemoveTrackWithContents {
            track: track.into(),
        });
    }
}

impl Studio {
    pub fn can_detach_audio(&self) -> bool {
        !self.saving
            && self
                .single_selected_clip()
                .is_some_and(|c| self.project.can_detach_audio(&c.id))
    }

    pub fn detach_audio(&mut self) {
        if !self.can_detach_audio() {
            self.status = "Error: select unlocked video with attached audio".into();
            return;
        }
        let clip = self.selected_clip().unwrap().id.clone();
        let track = self.allocate("track");
        let audio = self.allocate("clip");
        let before = self.revision;
        self.edit(Edit::DetachAudio {
            clip,
            track_id: track.clone(),
            audio_id: audio.clone(),
        });
        if self.revision != before {
            self.selected_track = track.clone();
            self.select(Some(Selection { track, clip: audio }));
        }
    }

    /// A timeline drag detaches into the requested row, in one history entry.
    pub(crate) fn detach_audio_to_track(
        &mut self,
        track: String,
        clips: Vec<String>,
        destination: String,
        start: Frame,
    ) {
        if self.saving || clips.is_empty() {
            self.status = "Error: select unlocked video with attached audio before dragging".into();
            return;
        }
        self.remember_ids();
        let pairs: Vec<_> = clips
            .into_iter()
            .map(|clip| (clip, self.allocate_reserved("clip")))
            .collect();
        let primary = pairs[0].1.clone();
        let others = pairs.iter().skip(1).map(|(_, id)| id.clone()).collect();
        let before = self.revision;
        self.edit(Edit::DetachAudioToTrack {
            track,
            clips: pairs,
            destination: destination.clone(),
            start,
        });
        if self.revision != before {
            self.select(Some(Selection {
                track: destination,
                clip: primary,
            }));
            self.additional_clips = others;
            self.status = "Audio detached. Video stays in place with its audio muted.".into();
        }
    }
}
