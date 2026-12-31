use super::*;

pub(super) fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}
pub(super) fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.abs()
}
pub(super) fn mul(a: i128, b: i128) -> Result<i128, Error> {
    a.checked_mul(b).ok_or(Error::Overflow)
}
pub(super) fn add(a: i128, b: i128) -> Result<i128, Error> {
    a.checked_add(b).ok_or(Error::Overflow)
}
pub(super) fn ceil(num: i128, den: i128) -> Result<i64, Error> {
    if num < 0 || den <= 0 {
        return Err(invalid("negative duration or invalid denominator"));
    }
    let value = add(num / den, i128::from(num % den != 0))?;
    i64::try_from(value).map_err(|_| Error::Overflow)
}
pub(super) fn fraction(num: i128, den: i128) -> Result<SourceFrame, Error> {
    if num < 0 || den <= 0 {
        return Err(invalid(
            "source position must be nonnegative with positive denominator",
        ));
    }
    let g = gcd(num, den);
    Ok(SourceFrame {
        num: i64::try_from(num / g).map_err(|_| Error::Overflow)?,
        den: u32::try_from(den / g).map_err(|_| Error::Overflow)?,
    })
}
pub(super) fn source_valid(v: SourceFrame) -> Result<(), Error> {
    if v.num < 0 || v.den == 0 || gcd(i128::from(v.num), i128::from(v.den)) != 1 {
        Err(invalid(
            "source position must be nonnegative, reduced and have a positive denominator",
        ))
    } else {
        Ok(())
    }
}
pub(super) fn difference(a: SourceFrame, b: SourceFrame) -> Result<(i128, i128), Error> {
    source_valid(a)?;
    source_valid(b)?;
    Ok((
        mul(i128::from(a.num), i128::from(b.den))?
            .checked_sub(mul(i128::from(b.num), i128::from(a.den))?)
            .ok_or(Error::Overflow)?,
        mul(i128::from(a.den), i128::from(b.den))?,
    ))
}
pub(super) fn source_add(at: SourceFrame, frames: i64, speed: Rate) -> Result<SourceFrame, Error> {
    source_valid(at)?;
    speed.validate()?;
    fraction(
        add(
            mul(i128::from(at.num), i128::from(speed.den))?,
            mul(
                mul(i128::from(frames), i128::from(speed.num))?,
                i128::from(at.den),
            )?,
        )?,
        mul(i128::from(at.den), i128::from(speed.den))?,
    )
}
pub(super) fn speed_valid(speed: Rate) -> Result<(), Error> {
    speed.validate()?;
    if u64::from(speed.num) * 16 < u64::from(speed.den)
        || u64::from(speed.num) > u64::from(speed.den) * 16
    {
        return Err(invalid("speed must be within 1/16..16"));
    }
    Ok(())
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            frame_rate: Rate { num: 30, den: 1 },
            sample_rate: 48000,
        }
    }
}
impl Track {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: TrackKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            muted: false,
            hidden: false,
            locked: false,
            clips: vec![],
        }
    }
}
impl Default for Project {
    fn default() -> Self {
        Self {
            profile: Profile::default(),
            assets: BTreeMap::new(),
            tracks: vec![
                Track::new("track-1", "V1", TrackKind::Video),
                Track::new("track-2", "A1", TrackKind::Audio),
            ],
            source_ranges: BTreeMap::new(),
            media_bins: vec![],
            asset_bins: BTreeMap::new(),
            markers: vec![],
            transitions: vec![],
            subtitle_tracks: vec![],
            notes: String::new(),
        }
    }
}
impl SourceFrame {
    pub fn integer(value: i64) -> Self {
        Self { num: value, den: 1 }
    }
    pub fn new(num: i64, den: u32) -> Result<Self, Error> {
        fraction(i128::from(num), i128::from(den))
    }
}
impl Asset {
    pub fn duration_at(&self, rate: Rate) -> Result<Frame, Error> {
        if self.duration.0 <= 0 {
            return Err(invalid("asset duration must be positive"));
        }
        Ok(self.duration.rescale_ceil(self.duration_rate, rate)?)
    }
    pub fn from_legacy(asset: &crate::domain::MediaAsset) -> Self {
        Self {
            path: asset.path.clone(),
            duration: asset.info.duration,
            duration_rate: asset.info.video.frame_rate,
            video: Some(asset.info.video.clone()),
            audio: asset.info.audio.clone(),
            still_image: false,
        }
    }
}
impl Clip {
    /// Absolute source position on the project FPS grid for integer-speed cuts.
    /// Local output frame zero always samples the in-point, even after a split.
    pub(crate) fn integer_source_frame(&self, local: i64) -> Option<i64> {
        if self.in_frame.den != 1 || self.out_frame.den != 1 || self.speed.den != 1 || local < 0 {
            return None;
        }
        let offset = local.checked_mul(i64::from(self.speed.num))?;
        let frame = self.in_frame.num.checked_add(offset)?;
        (frame < self.out_frame.num).then_some(frame)
    }

    pub fn duration(&self) -> Result<Frame, Error> {
        speed_valid(self.speed)?;
        let (n, d) = difference(self.out_frame, self.in_frame)?;
        if n <= 0 {
            return Err(invalid("clip source range must be nonempty"));
        }
        Ok(Frame(ceil(
            mul(n, i128::from(self.speed.den))?,
            mul(d, i128::from(self.speed.num))?,
        )?))
    }
    pub fn end(&self) -> Result<Frame, Error> {
        if self.start.0 < 0 {
            return Err(invalid("clip start must be nonnegative"));
        }
        Ok(Frame(
            self.start
                .0
                .checked_add(self.duration()?.0)
                .ok_or(Error::Overflow)?,
        ))
    }
}
impl Project {
    pub fn duration(&self) -> Result<Frame, Error> {
        let mut end = Frame(0);
        for track in &self.tracks {
            for clip in &track.clips {
                end = end.max(clip.end()?);
            }
        }
        for track in &self.subtitle_tracks {
            for cue in &track.cues {
                end = end.max(cue.end);
            }
        }
        Ok(end)
    }
    pub fn find_transition(&self, id: &str) -> Option<&Transition> {
        self.transitions.iter().find(|t| t.id == id)
    }
    pub fn transition_window(&self, id: &str) -> Result<TransitionWindow, Error> {
        let edge = self
            .find_transition(id)
            .ok_or_else(|| Error::NotFound(format!("transition {id}")))?;
        let (_, left) = self
            .find_clip(&edge.left_clip)
            .ok_or_else(|| Error::NotFound(edge.left_clip.clone()))?;
        let (_, right) = self
            .find_clip(&edge.right_clip)
            .ok_or_else(|| Error::NotFound(edge.right_clip.clone()))?;
        Ok(TransitionWindow {
            start: right.start,
            end: left.end()?,
        })
    }
    pub fn subtitle_track(&self, id: &str) -> Option<&SubtitleTrack> {
        self.subtitle_tracks.iter().find(|t| t.id == id)
    }
    pub fn find_subtitle(&self, id: &str) -> Option<(&SubtitleTrack, &SubtitleCue)> {
        self.subtitle_tracks
            .iter()
            .find_map(|t| t.cues.iter().find(|c| c.id == id).map(|c| (t, c)))
    }
    pub fn find_clip(&self, id: &str) -> Option<(&Track, &Clip)> {
        self.tracks
            .iter()
            .find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t, c)))
    }
    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn from_legacy(old: &crate::domain::Project) -> Result<Self, Error> {
        crate::domain::validate(old)?;
        let mut project = Self {
            profile: Profile {
                width: old.profile.width,
                height: old.profile.height,
                frame_rate: old.profile.frame_rate,
                sample_rate: old.profile.audio.sample_rate,
            },
            assets: old
                .assets
                .iter()
                .map(|(id, a)| (id.clone(), Asset::from_legacy(a)))
                .collect(),
            tracks: vec![Track::new("track-1", "V1", TrackKind::Video)],
            source_ranges: BTreeMap::new(),
            media_bins: vec![],
            asset_bins: BTreeMap::new(),
            markers: vec![],
            transitions: vec![],
            subtitle_tracks: vec![],
            notes: String::new(),
        };
        let mut start = Frame(0);
        for (i, c) in old.track.clips.iter().enumerate() {
            let length = c.duration()?;
            project.tracks[0].clips.push(Clip {
                id: format!("legacy-clip-{}", i + 1),
                asset_id: c.asset_id.clone(),
                start,
                in_frame: SourceFrame::integer(c.in_frame.0),
                out_frame: SourceFrame::integer(c.out_frame.0),
                speed: Rate { num: 1, den: 1 },
                effects: Effects::neutral(length),
            });
            start = start.checked_add(length)?;
        }
        validate(&project)?;
        Ok(project)
    }
}
