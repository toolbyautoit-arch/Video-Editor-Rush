use super::model::{difference, invalid, source_add};
use super::*;
fn track(p: &Project, id: &str) -> Result<usize, Error> {
    p.tracks
        .iter()
        .position(|t| t.id == id)
        .ok_or_else(|| Error::NotFound(format!("track {id}")))
}
fn clip(p: &Project, id: &str) -> Result<(usize, usize), Error> {
    p.tracks
        .iter()
        .enumerate()
        .find_map(|(t, v)| v.clips.iter().position(|c| c.id == id).map(|c| (t, c)))
        .ok_or_else(|| Error::NotFound(format!("clip {id}")))
}
fn unlocked(p: &Project, t: usize) -> Result<(), Error> {
    if p.tracks[t].locked {
        Err(Error::Locked(p.tracks[t].id.clone()))
    } else {
        Ok(())
    }
}

impl Project {
    /// Whether this clip can supply a new, independent audio track.
    pub fn can_detach_audio(&self, clip: &str) -> bool {
        self.detach_source(clip).is_ok()
    }

    fn detach_source(&self, id: &str) -> Result<(usize, usize), Error> {
        let (t, c) = clip(self, id)?;
        unlocked(self, t)?;
        super::extras::incident(self, id)?;
        let track = &self.tracks[t];
        let source = &track.clips[c];
        if track.muted || source.effects.audio_muted {
            return Err(Error::Unsupported("cannot detach muted audio".into()));
        }
        if track.kind != TrackKind::Video
            || !self
                .assets
                .get(&source.asset_id)
                .is_some_and(|a| a.video.is_some() && a.audio.is_some())
        {
            return Err(Error::Unsupported(
                "detach audio requires an A/V clip on a video track".into(),
            ));
        }
        if self.tracks.len() >= super::validation::MAX_TRACKS
            || self
                .tracks
                .iter()
                .map(|track| track.clips.len())
                .sum::<usize>()
                >= super::validation::MAX_CLIPS
        {
            return Err(Error::Limit("no room for another track and clip".into()));
        }
        Ok((t, c))
    }
}

fn ripple(p: &mut Project, t: usize, except: &str, from: Frame, delta: i64) -> Result<(), Error> {
    for c in &mut p.tracks[t].clips {
        if c.id != except && c.start >= from {
            c.start = Frame(c.start.0.checked_add(delta).ok_or(Error::Overflow)?);
        }
    }
    Ok(())
}
// Count all non-root nodes before cloning; top-level Batch permits exactly 256 edits.
fn preflight(e: &Edit, depth: usize, count: &mut usize) -> Result<(), Error> {
    if depth > 0 || !matches!(e, Edit::Batch(_)) {
        *count += 1;
    }
    if *count > 256 || depth > 8 {
        return Err(Error::Limit(
            "batch supports at most 256 edits and nesting depth 8".into(),
        ));
    }
    if let Edit::Batch(edits) = e {
        if edits.len() > 256 {
            return Err(Error::Limit("batch has more than 256 edits".into()));
        }
        for e in edits {
            preflight(e, depth + 1, count)?;
        }
    }
    Ok(())
}
pub fn apply(project: &Project, edit: Edit) -> Result<Project, Error> {
    preflight(&edit, 0, &mut 0)?;
    validate(project)?;
    let mut next = project.clone();
    run(&mut next, edit)?;
    validate(&next)?;
    Ok(next)
}
fn run(p: &mut Project, e: Edit) -> Result<(), Error> {
    match &e {
        Edit::Move { clip, .. }
        | Edit::Split { clip, .. }
        | Edit::Trim { clip, .. }
        | Edit::Remove { clip, .. }
        | Edit::SetSpeed { clip, .. } => super::extras::incident(p, clip)?,
        _ => {}
    }
    match e {
        bin @ (Edit::AddMediaBin { .. }
        | Edit::RenameMediaBin { .. }
        | Edit::RemoveMediaBin { .. }
        | Edit::SetAssetBin { .. }) => super::media_bins::run(p, bin)?,
        Edit::SetSourceRange { asset_id, range } => super::source_range::set(p, asset_id, range)?,
        extra @ (Edit::AddTransition { .. }
        | Edit::SetTransitionDuration { .. }
        | Edit::RemoveTransition { .. }
        | Edit::AddSubtitleTrack { .. }
        | Edit::RemoveSubtitleTrack { .. }
        | Edit::SetSubtitleTrackFlags { .. }
        | Edit::RenameSubtitleTrack { .. }
        | Edit::ReorderSubtitleTrack { .. }
        | Edit::AddSubtitle { .. }
        | Edit::UpdateSubtitle { .. }
        | Edit::RemoveSubtitle { .. }
        | Edit::SplitSubtitle { .. }
        | Edit::ImportSubtitles { .. }) => super::extras::run(p, extra)?,
        Edit::Batch(edits) => {
            for e in edits {
                run(p, e)?;
            }
        }
        Edit::AddTrack { track, index } => {
            if index > p.tracks.len() {
                return Err(invalid("track insertion index out of bounds"));
            }
            p.tracks.insert(index, track);
        }
        Edit::RemoveTrack { track: id } => {
            let t = track(p, &id)?;
            unlocked(p, t)?;
            if !p.tracks[t].clips.is_empty() {
                return Err(invalid("only empty tracks can be removed"));
            }
            p.tracks.remove(t);
        }
        Edit::RemoveTrackWithContents { track: id } => {
            let t = track(p, &id)?;
            unlocked(p, t)?;
            let removed = p.tracks.remove(t);
            let clips: std::collections::BTreeSet<_> =
                removed.clips.iter().map(|clip| clip.id.as_str()).collect();
            p.transitions.retain(|edge| {
                !clips.contains(edge.left_clip.as_str())
                    && !clips.contains(edge.right_clip.as_str())
            });
        }
        Edit::ReorderTrack { track: id, to } => {
            let t = track(p, &id)?;
            unlocked(p, t)?;
            if to >= p.tracks.len() {
                return Err(invalid("track reorder index out of bounds"));
            }
            let v = p.tracks.remove(t);
            p.tracks.insert(to, v);
        }
        Edit::SetTrackFlags {
            track: id,
            muted,
            hidden,
            locked,
        } => {
            let t = track(p, &id)?;
            p.tracks[t].muted = muted;
            p.tracks[t].hidden = hidden;
            p.tracks[t].locked = locked;
        }
        Edit::RenameTrack { track: id, name } => {
            let t = track(p, &id)?;
            unlocked(p, t)?;
            p.tracks[t].name = name;
        }
        Edit::Insert { track: id, clip } => {
            let t = track(p, &id)?;
            unlocked(p, t)?;
            p.tracks[t].clips.push(clip);
        }
        Edit::Move {
            clip: id,
            track: dest,
            start,
        } => {
            let (t, c) = clip(p, &id)?;
            let d = track(p, &dest)?;
            unlocked(p, t)?;
            unlocked(p, d)?;
            let mut value = p.tracks[t].clips.remove(c);
            value.start = start;
            p.tracks[d].clips.push(value);
        }
        Edit::DetachAudio {
            clip: id,
            track_id,
            audio_id,
        } => {
            let (t, c) = p.detach_source(&id)?;
            if track_id == audio_id {
                return Err(invalid("track and clip identifiers must differ"));
            }
            for new_id in [&track_id, &audio_id] {
                super::validation::id(new_id)?;
                if p.track(new_id).is_some() || p.find_clip(new_id).is_some() {
                    return Err(invalid("duplicate track or clip identifier"));
                }
            }
            let n = p
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Audio)
                .count()
                + 1;
            let mut audio = Track::new(track_id, format!("A{n}"), TrackKind::Audio);
            let source = &mut p.tracks[t].clips[c];
            let fx = &source.effects;
            audio.clips.push(Clip {
                id: audio_id,
                asset_id: source.asset_id.clone(),
                start: source.start,
                in_frame: source.in_frame,
                out_frame: source.out_frame,
                speed: source.speed,
                effects: Effects {
                    enabled: fx.enabled,
                    offset: fx.offset,
                    volume: fx.volume.clone(),
                    fade_in: fx.fade_in,
                    fade_out: fx.fade_out,
                    ..Effects::neutral(fx.length)
                },
            });
            source.effects.audio_muted = true;
            // Rows display in reverse storage order, so insert before the source.
            p.tracks.insert(t, audio);
        }
        Edit::Split {
            clip: id,
            at,
            right_id,
        } => {
            let (t, c) = clip(p, &id)?;
            unlocked(p, t)?;
            super::validation::id(&right_id)?;
            if p.find_clip(&right_id).is_some() {
                return Err(invalid("split right identifier already exists"));
            }
            let old = &p.tracks[t].clips[c];
            let end = old.end()?;
            if at <= old.start || at >= end {
                return Err(invalid("split must be strictly inside clip"));
            }
            let local = at.0.checked_sub(old.start.0).ok_or(Error::Overflow)?;
            let boundary = source_add(old.in_frame, local, old.speed)?;
            let mut right = old.clone();
            right.id = right_id;
            right.start = at;
            right.in_frame = boundary;
            right.effects.offset = Frame(
                right
                    .effects
                    .offset
                    .0
                    .checked_add(local)
                    .ok_or(Error::Overflow)?,
            );
            p.tracks[t].clips[c].out_frame = boundary;
            p.tracks[t].clips.insert(c + 1, right);
        }
        Edit::Trim {
            clip: id,
            in_frame,
            out_frame,
            ripple: should_ripple,
        } => {
            let (t, c) = clip(p, &id)?;
            unlocked(p, t)?;
            let old = p.tracks[t].clips[c].clone();
            let old_duration = old.duration()?;
            // The preserved effect window has integer project-frame time. Never truncate or restart it.
            let (n, d) = difference(in_frame, old.in_frame)?;
            let numerator = n
                .checked_mul(i128::from(old.speed.den))
                .ok_or(Error::Overflow)?;
            let denominator = d
                .checked_mul(i128::from(old.speed.num))
                .ok_or(Error::Overflow)?;
            if numerator % denominator != 0 {
                return Err(Error::Unsupported(
                    "trim requires an exact integral effect-clock delta".into(),
                ));
            }
            let offset = i128::from(old.effects.offset.0)
                .checked_add(numerator / denominator)
                .ok_or(Error::Overflow)?;
            if offset < 0 {
                return Err(invalid("trim extension would make effect offset negative"));
            }
            let new = &mut p.tracks[t].clips[c];
            new.in_frame = in_frame;
            new.out_frame = out_frame;
            new.effects.offset = Frame(i64::try_from(offset).map_err(|_| Error::Overflow)?);
            let duration = new.duration()?;
            if should_ripple {
                ripple(
                    p,
                    t,
                    &id,
                    old.end()?,
                    duration
                        .0
                        .checked_sub(old_duration.0)
                        .ok_or(Error::Overflow)?,
                )?;
            }
        }
        Edit::Remove {
            clip: id,
            ripple: should_ripple,
        } => {
            let (t, c) = clip(p, &id)?;
            unlocked(p, t)?;
            let old = p.tracks[t].clips.remove(c);
            if should_ripple {
                ripple(p, t, &id, old.end()?, -old.duration()?.0)?;
            }
        }
        Edit::SetSpeed {
            clip: id,
            speed,
            ripple: should_ripple,
        } => {
            let (t, c) = clip(p, &id)?;
            unlocked(p, t)?;
            let old = p.tracks[t].clips[c].clone();
            p.tracks[t].clips[c].speed = speed;
            let duration = p.tracks[t].clips[c].duration()?;
            if should_ripple {
                ripple(
                    p,
                    t,
                    &id,
                    old.end()?,
                    duration
                        .0
                        .checked_sub(old.duration()?.0)
                        .ok_or(Error::Overflow)?,
                )?;
            }
        }
        Edit::SetEffects { clip: id, effects } => {
            let (t, c) = clip(p, &id)?;
            unlocked(p, t)?;
            p.tracks[t].clips[c].effects = effects;
        }
        Edit::SetProfile { profile } => {
            super::validation::profile(&profile)?;
            if profile.frame_rate != p.profile.frame_rate && !profile_can_change_frame_rate(p) {
                return Err(Error::Unsupported(
                    "frame rate changes on populated projects require explicit retiming".into(),
                ));
            }
            p.profile = profile;
        }
        Edit::SetNotes { notes } => p.notes = notes,
        Edit::AddMarker { marker } => p.markers.push(marker),
        Edit::UpdateMarker { index, replacement } => {
            let marker = p
                .markers
                .get_mut(index)
                .ok_or_else(|| invalid("marker index out of bounds"))?;
            *marker = replacement;
        }
        Edit::RemoveMarker { index } => {
            if index >= p.markers.len() {
                return Err(invalid("marker index out of bounds"));
            }
            p.markers.remove(index);
        }
    }
    // Validate each member, preventing a batch from bypassing locks/identity/range rules using an invalid intermediate state.
    validate(p)
}
