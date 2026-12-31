use super::*;
use crate::timeline::SourceRange;
impl Studio {
    /// Read-only document generation and revision. Undo/redo changes the revision even on ABA.
    pub fn gesture_stamp(&self) -> (u64, u64) {
        (self.analysis_epoch(), self.revision)
    }
    pub fn set_source_range(&mut self, asset: AssetId, range: Option<SourceRange>) {
        if self.saving {
            self.status =
                "Error: cannot change a source range while a project save is pending".into();
            return;
        }
        self.edit(Edit::SetSourceRange {
            asset_id: asset,
            range,
        });
    }
    /// The single append/drop constructor. Resolve the current canonical source bounds at commit.
    pub fn insert_asset_at(&mut self, asset: AssetId, track: String, start: Frame) {
        if self.saving {
            self.status = "Error: cannot insert media while a project save is pending".into();
            return;
        }
        let prepared = (|| -> Outcome<(Clip, bool)> {
            let range = self
                .project
                .source_range(&asset)
                .map_err(|e| e.to_string())?;
            let a = self.project.assets.get(&asset).ok_or("unknown asset")?;
            let t = self
                .project
                .track(&track)
                .ok_or("select a destination track")?;
            if t.locked {
                return Err(format!("track is locked: {track}"));
            }
            if t.kind == TrackKind::Audio && a.audio.is_none() {
                return Err("this source has no audio stream".into());
            }
            if t.kind == TrackKind::Video && a.video.is_none() {
                return Err("asset is incompatible with the selected track".into());
            }
            let mut clip = Clip {
                id: String::new(),
                asset_id: asset,
                start,
                in_frame: range.in_frame,
                out_frame: range.out_frame,
                speed: Rate { num: 1, den: 1 },
                effects: Effects::neutral(Frame(1)),
            };
            let duration = clip.duration().map_err(|e| e.to_string())?;
            clip.end().map_err(|e| e.to_string())?;
            clip.effects = Effects::neutral(duration);
            Ok((clip, t.kind == TrackKind::Audio && a.video.is_some()))
        })();
        match prepared {
            Ok((mut clip, audio_only)) => {
                clip.id = self.allocate("clip");
                let id = clip.id.clone();
                let before = self.revision;
                self.edit(Edit::Insert {
                    track: track.clone(),
                    clip,
                });
                if self.revision != before {
                    if audio_only {
                        self.status = "Added audio only from the video source.".into();
                    }
                    self.select(Some(Selection { track, clip: id }));
                }
            }
            Err(error) => self.status = format!("Error: {error}"),
        }
    }
}
