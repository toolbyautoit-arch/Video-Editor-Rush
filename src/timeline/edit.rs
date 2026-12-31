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
        self.check_attached_audio(&self.tracks[t], &self.tracks[t].clips[c])?;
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

    fn check_attached_audio(&self, track: &Track, source: &Clip) -> Result<(), Error> {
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
                "detach audio requires a video clip with an audio stream".into(),
            ));
        }
        Ok(())
    }
}

fn take_audio(source: &mut Clip, id: String) -> Clip {
    source.effects.audio_muted = true;
    let fx = &source.effects;
    Clip {
        id,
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
    }
}

fn detach_audio_to_track(
    p: &mut Project,
    source: &str,
    clips: Vec<(String, String)>,
    destination: &str,
    start: Frame,
) -> Result<(), Error> {
    let (t, d) = (track(p, source)?, track(p, destination)?);
    unlocked(p, t)?;
    unlocked(p, d)?;
    if p.tracks[d].kind != TrackKind::Audio || start.0 < 0 {
        return Err(invalid("drop audio on an audio track at a valid frame"));
    }
    let count = clips.len();
    if count == 0 || count > p.tracks[t].clips.len() {
        return Err(invalid("invalid audio selection size"));
    }
    let mut ids: std::collections::HashMap<_, _> = clips.into_iter().collect();
    if p.transitions
        .iter()
        .any(|e| ids.contains_key(&e.left_clip) || ids.contains_key(&e.right_clip))
    {
        return Err(Error::Unsupported(
            "remove the incident transition before detaching audio".into(),
        ));
    }
    let mut selected = Vec::with_capacity(count);
    let mut first = Frame(i64::MAX);
    for (i, clip) in p.tracks[t].clips.iter().enumerate() {
        if let Some(audio_id) = ids.remove(&clip.id) {
            p.check_attached_audio(&p.tracks[t], clip)?;
            if p.track(&audio_id).is_some() {
                return Err(invalid("duplicate track or clip identifier"));
            }
            first = first.min(clip.start);
            selected.push((i, audio_id));
        }
    }
    if selected.len() != count {
        return Err(invalid("selection contains duplicate or missing clips"));
    }
    // Apply to the private copy. The final project validation rejects overlap,
    // duplicate identifiers and clip limits atomically, including the mute.
    let delta = start.0.checked_sub(first.0).ok_or(Error::Overflow)?;
    for (i, id) in selected {
        let mut audio = take_audio(&mut p.tracks[t].clips[i], id);
        audio.start = Frame(audio.start.0.checked_add(delta).ok_or(Error::Overflow)?);
        p.tracks[d].clips.push(audio);
    }
    Ok(())
}

fn ripple(p: &mut Project, t: usize, except: &str, from: Frame, delta: i64) -> Result<(), Error> {
    for c in &mut p.tracks[t].clips {
        if c.id != except && c.start >= from {
            c.start = Frame(c.start.0.checked_add(delta).ok_or(Error::Overflow)?);
        }
    }
    Ok(())
}

fn remove_clips(p: &mut Project, id: &str, clips: Vec<String>, ripple: bool) -> Result<(), Error> {
    let t = track(p, id)?;
    unlocked(p, t)?;
    let count = clips.len();
    let track = &mut p.tracks[t];
    if count == 0 || count > track.clips.len() {
        return Err(invalid("invalid selection size"));
    }
    let ids: std::collections::HashSet<_> = clips.into_iter().collect();
    if p.transitions
        .iter()
        .any(|edge| ids.contains(&edge.left_clip) || ids.contains(&edge.right_clip))
    {
        return Err(Error::Unsupported(
            "remove the incident transition before cutting".into(),
        ));
    }
    if ripple {
        // Track storage can be out of order. Walk references chronologically
        // so survivors keep their storage order and any gaps between them.
        let mut ordered: Vec<_> = track.clips.iter_mut().collect();
        ordered.sort_unstable_by_key(|c| c.start);
        let mut removed = 0_i64;
        for c in ordered {
            if ids.contains(&c.id) {
                removed = removed
                    .checked_add(c.duration()?.0)
                    .ok_or(Error::Overflow)?;
            } else {
                c.start = Frame(c.start.0.checked_sub(removed).ok_or(Error::Overflow)?);
            }
        }
    }
    let before = track.clips.len();
    track.clips.retain(|clip| !ids.contains(&clip.id));
    if before - track.clips.len() != count {
        return Err(invalid("selection contains duplicate or missing clips"));
    }
    Ok(())
}

/// Dropping at the start should also work when it is occupied. Keep a free
/// landing untouched, including any clips that fit between selected members.
fn make_room_at_origin(track: &mut Track, moving: &[Clip], same_track: bool) -> Result<(), Error> {
    let first = moving[0].start.0;
    let span = moving.last().unwrap().end()?.0 - first;
    let mut collision = false;
    for clip in &track.clips {
        let end = clip.end()?.0;
        let i = moving.partition_point(|c| c.start.0 - first < end);
        if i > 0 && moving[i - 1].end()?.0 - first > clip.start.0 {
            collision = true;
            break;
        }
    }
    if !collision {
        return Ok(());
    }

    let mut remaining: Vec<_> = track.clips.iter_mut().collect();
    remaining.sort_unstable_by_key(|c| c.start);
    let (mut removed, mut cursor, mut insert) = (0, 0, None);
    for clip in remaining {
        if same_track {
            // Remove each consecutive run once, including its internal gaps.
            // Those gaps travel with the selection. Unrelated gaps stay put.
            let next = moving.partition_point(|c| c.start < clip.start);
            if next > cursor {
                removed += moving[next - 1].end()?.0 - moving[cursor].start.0;
                cursor = next;
            }
        }
        let compacted = clip.start.0 - removed;
        let shift = *insert.get_or_insert((span - compacted).max(0));
        clip.start = Frame(compacted.checked_add(shift).ok_or(Error::Overflow)?);
    }
    Ok(())
}

fn move_clips(
    p: &mut Project,
    source: &str,
    clips: Vec<String>,
    destination: &str,
    start: Frame,
) -> Result<(), Error> {
    let (t, d) = (track(p, source)?, track(p, destination)?);
    unlocked(p, t)?;
    unlocked(p, d)?;
    if p.tracks[t].kind != p.tracks[d].kind {
        return Err(invalid("move clips to a track of the same type"));
    }
    let count = clips.len();
    if count < 2 || count > p.tracks[t].clips.len() || start.0 < 0 {
        return Err(invalid("invalid group move"));
    }
    let ids: std::collections::HashSet<_> = clips.into_iter().collect();
    if p.transitions
        .iter()
        .any(|e| ids.contains(&e.left_clip) || ids.contains(&e.right_clip))
    {
        return Err(Error::Unsupported(
            "remove the incident transition before moving".into(),
        ));
    }
    // Extract on apply's private copy. No intermediate overlap or batch-size
    // limit when moving neighboring clips through their old positions.
    let mut moving: Vec<_> = p.tracks[t]
        .clips
        .extract_if(.., |c| ids.contains(&c.id))
        .collect();
    if moving.len() != count {
        return Err(invalid("selection contains duplicate or missing clips"));
    }
    moving.sort_unstable_by_key(|c| c.start);
    let delta = start.0 - moving[0].start.0;
    if start == Frame(0) {
        make_room_at_origin(&mut p.tracks[d], &moving, t == d)?;
    }
    for clip in &mut moving {
        clip.start = Frame(clip.start.0.checked_add(delta).ok_or(Error::Overflow)?);
    }
    p.tracks[d].clips.extend(moving);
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
        Edit::Paste {
            track,
            clip,
            source_kind,
            split_id,
        } => {
            return run(
                p,
                Edit::PasteClips {
                    track,
                    at: clip.start,
                    clips: vec![clip],
                    source_kind,
                    split_id,
                },
            );
        }
        Edit::PasteClips {
            track: id,
            at,
            mut clips,
            source_kind,
            split_id,
        } => {
            let t = track(p, &id)?;
            unlocked(p, t)?;
            if p.tracks[t].kind != source_kind {
                return Err(invalid("clipboard track kind is incompatible"));
            }
            if clips.is_empty() {
                return Err(invalid("cannot paste an empty selection"));
            }
            if clips.len() > super::validation::MAX_CLIPS {
                return Err(Error::Limit("16384 clips".into()));
            }
            let mut end = at;
            for clip in &mut clips {
                clip.start = end;
                end = clip.end()?;
            }
            // Storage order isn't chronological. Only the gap before the first
            // occupied frame can absorb the paste without moving followers.
            let mut occupied = end;
            for existing in &p.tracks[t].clips {
                if existing.start >= at {
                    occupied = occupied.min(existing.start);
                } else if existing.end()? > at {
                    // A transition crossing `at` always has a straddling clip;
                    // Split's incident guard rejects it, even at the seam.
                    let split = Edit::Split {
                        clip: existing.id.clone(),
                        at,
                        right_id: split_id.ok_or_else(|| {
                            invalid("paste inside a clip requires a fresh split ID")
                        })?,
                    };
                    run(p, split)?;
                    occupied = at;
                    break;
                }
            }
            if occupied < end {
                let delta = end.0.checked_sub(occupied.0).ok_or(Error::Overflow)?;
                // Move the entire suffix together, including intact transition pairs.
                ripple(p, t, &clips[0].id, occupied, delta)?;
            }
            p.tracks[t].clips.extend(clips);
        }
        Edit::LiftClips { track, clips } => remove_clips(p, &track, clips, false)?,
        Edit::RippleDeleteClips { track, clips } => remove_clips(p, &track, clips, true)?,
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
        Edit::MoveClips {
            track,
            clips,
            destination,
            start,
        } => {
            move_clips(p, &track, clips, &destination, start)?;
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
            audio
                .clips
                .push(take_audio(&mut p.tracks[t].clips[c], audio_id));
            // Rows display in reverse storage order, so insert before the source.
            p.tracks.insert(t, audio);
        }
        Edit::DetachAudioToTrack {
            track,
            clips,
            destination,
            start,
        } => detach_audio_to_track(p, &track, clips, &destination, start)?,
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
