use super::*;

impl Studio {
    pub fn analysis_epoch(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn extra_selection(&self) -> Option<&ExtraSelection> {
        self.extra.as_ref()
    }
    pub fn selected_transition(&self) -> Option<&timeline::Transition> {
        let ExtraSelection::Transition(id) = self.extra.as_ref()? else {
            return None;
        };
        self.project.transitions.iter().find(|t| &t.id == id)
    }
    pub fn select_transition(&mut self, id: &str) {
        self.select(None);
        self.extra = self
            .project
            .transitions
            .iter()
            .any(|t| t.id == id)
            .then(|| ExtraSelection::Transition(id.into()));
    }
    pub fn selected_subtitle(&self) -> Option<(&timeline::SubtitleTrack, &timeline::SubtitleCue)> {
        let ExtraSelection::Subtitle { track, cue } = self.extra.as_ref()? else {
            return None;
        };
        let t = self
            .project
            .subtitle_tracks
            .iter()
            .find(|t| &t.id == track)?;
        Some((t, t.cues.iter().find(|c| &c.id == cue)?))
    }
    pub fn select_subtitle(&mut self, track: &str, cue: &str) {
        self.select(None);
        self.extra = self
            .project
            .subtitle_tracks
            .iter()
            .any(|t| t.id == track && t.cues.iter().any(|c| c.id == cue))
            .then(|| ExtraSelection::Subtitle {
                track: track.into(),
                cue: cue.into(),
            });
    }
    pub(super) fn clamp_extra(&mut self) {
        let valid = match &self.extra {
            Some(ExtraSelection::Transition(_)) => self.selected_transition().is_some(),
            Some(ExtraSelection::Subtitle { .. }) => self.selected_subtitle().is_some(),
            None => true,
        };
        if !valid {
            self.extra = None;
        }
        if self.extra.is_some() {
            self.selected = None;
        }
    }
    pub fn add_crossfade(&mut self, duration: Frame) {
        let pair = (|| {
            if self.selection_count() != 1 {
                return None;
            }
            let selection = self.selected.as_ref()?;
            let track = self.project.track(&selection.track)?;
            let mut clips: Vec<_> = track.clips.iter().collect();
            clips.sort_by_key(|c| (c.start, &c.id));
            let i = clips.iter().position(|c| c.id == selection.clip)?;
            let left = clips[i];
            let right = *clips.get(i + 1)?;
            (left.end().ok()? == right.start).then(|| (left.id.clone(), right.id.clone()))
        })();
        let Some((left_clip, right_clip)) = pair else {
            self.status = "Error: select a clip with a next touching clip on the same track".into();
            return;
        };
        let id = self.allocate("transition");
        let before = self.revision;
        self.edit(Edit::AddTransition {
            transition: timeline::Transition {
                id: id.clone(),
                left_clip,
                right_clip,
                duration,
                kind: timeline::TransitionKind::Crossfade,
            },
        });
        if self.revision != before {
            self.select_transition(&id);
        }
    }
    pub fn set_crossfade_duration(&mut self, duration: Frame) {
        if let Some(t) = self.selected_transition() {
            self.edit(Edit::SetTransitionDuration {
                transition: t.id.clone(),
                duration,
            });
        }
    }
    pub fn remove_crossfade(&mut self) {
        if let Some(t) = self.selected_transition() {
            self.edit(Edit::RemoveTransition {
                transition: t.id.clone(),
            });
        }
    }
    pub fn add_subtitle_track(&mut self) {
        let id = self.allocate("subtitle-track");
        self.edit(Edit::AddSubtitleTrack {
            track: timeline::SubtitleTrack {
                id,
                name: format!("Subtitles {}", self.project.subtitle_tracks.len() + 1),
                hidden: false,
                locked: false,
                cues: vec![],
            },
            index: self.project.subtitle_tracks.len(),
        });
    }
    pub fn add_subtitle(&mut self, track: &str) {
        let Some(end) = self.playhead.checked_add(90) else {
            self.status = "Error: subtitle time overflow".into();
            return;
        };
        let id = self.allocate("subtitle");
        let before = self.revision;
        self.edit(Edit::AddSubtitle {
            track: track.into(),
            cue: timeline::SubtitleCue {
                id: id.clone(),
                start: Frame(self.playhead),
                end: Frame(end),
                text: "Subtitle".into(),
                style: Default::default(),
            },
        });
        if self.revision != before {
            self.select_subtitle(track, &id);
        }
    }
    pub fn update_subtitle(&mut self, mut replacement: timeline::SubtitleCue) {
        let Some((_, cue)) = self.selected_subtitle() else {
            self.status = "Error: select a subtitle to update".into();
            return;
        };
        if cue.id != replacement.id {
            self.status = "Error: subtitle identity must remain unchanged".into();
            return;
        }
        replacement.text = replacement.text.replace("\r\n", "\n").replace('\r', "\n");
        self.edit(Edit::UpdateSubtitle {
            cue: cue.id.clone(),
            replacement,
        });
    }
    pub fn import_subtitles(
        &mut self,
        path: PathBuf,
        format: subtitle_io::SubtitleFormat,
        track: String,
    ) {
        if self.saving {
            self.status = "Error: cannot import subtitles while a project save is pending".into();
            return;
        }
        let Some(target) = self
            .project
            .subtitle_tracks
            .iter()
            .find(|t| t.id == track)
            .cloned()
        else {
            self.status = "Error: subtitle target track does not exist".into();
            return;
        };
        if target.locked {
            self.status = "Error: subtitle target track is locked".into();
            return;
        }
        let prefix = self.allocate("subtitle-import");
        let ticket = self.ticket();
        if self.enqueue(
            ticket,
            Work::ImportSubtitles {
                path,
                base: self.base_dir.clone(),
                format,
                target,
                rate: self.project.profile.frame_rate,
                prefix,
            },
        ) {
            self.pending_subtitles.insert(ticket);
            self.status = "Importing subtitles".into();
        }
    }
    /// Export an immutable project/track snapshot to a new sidecar file.
    ///
    /// Generation/revision cancellation is best-effort before atomic no-replace
    /// publication, not a freshness guarantee at the filesystem link. Edits,
    /// New/Open, or Drop can race the final check/link: the captured coherent
    /// snapshot may finish afterward. Late replies never alter a newer document.
    /// No filesystem I/O or publication lock is taken on the caller/UI thread.
    pub fn export_subtitles(
        &mut self,
        path: PathBuf,
        format: subtitle_io::SubtitleFormat,
        track: String,
    ) {
        if self.saving {
            self.status = "Error: cannot export subtitles while a project save is pending".into();
            return;
        }
        let Some(target) = self
            .project
            .subtitle_tracks
            .iter()
            .find(|t| t.id == track)
            .cloned()
        else {
            self.status = "Error: subtitle target track does not exist".into();
            return;
        };
        let ticket = self.ticket();
        if self.enqueue(
            ticket,
            Work::ExportSubtitles {
                path,
                base: self.base_dir.clone(),
                format,
                target,
                project: self.project.clone(),
                document: self.document_path.clone(),
            },
        ) {
            self.status = "Exporting subtitles".into();
        }
    }
}
