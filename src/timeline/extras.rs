use super::model::invalid;
use super::*;
use std::collections::BTreeSet;
pub(super) fn validate_extras(p: &Project) -> Result<(), Error> {
    if p.transitions.len() > 16384 {
        return Err(Error::Limit("16384 transitions".into()));
    }
    let mut ids = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    for e in &p.transitions {
        super::validation::id(&e.id)?;
        if !ids.insert(&e.id) || !pairs.insert((&e.left_clip, &e.right_clip)) {
            return Err(invalid("duplicate transition identifier or pair"));
        }
        let (lt, l) = p
            .find_clip(&e.left_clip)
            .ok_or_else(|| Error::NotFound(e.left_clip.clone()))?;
        let (rt, r) = p
            .find_clip(&e.right_clip)
            .ok_or_else(|| Error::NotFound(e.right_clip.clone()))?;
        if lt.id != rt.id
            || l.id == r.id
            || l.start >= r.start
            || e.duration.0 < 2
            || e.duration >= l.duration()?
            || e.duration >= r.duration()?
            || l.end()?.0.checked_sub(r.start.0) != Some(e.duration.0)
        {
            return Err(invalid(
                "transition requires chronological same-track adjacent clips and 2 <= duration < both clip durations",
            ));
        }
    }
    let mut seen = 0;
    for t in &p.tracks {
        let mut clips: Vec<_> = t.clips.iter().collect();
        clips.sort_by_key(|c| (c.start, &c.id));
        for w in clips.windows(2) {
            let edge = pairs.contains(&(&w[0].id, &w[1].id));
            let overlaps = w[0].end()? > w[1].start;
            if edge != overlaps {
                return Err(invalid(
                    "same-track overlap requires exactly one explicit adjacent transition",
                ));
            }
            if edge {
                seen += 1;
            }
        }
        for w in clips.windows(3) {
            if w[0].end()? > w[2].start {
                return Err(invalid("nested or triple-active transition windows"));
            }
        }
    }
    if seen != p.transitions.len() {
        return Err(invalid("transition clips must be chronological neighbors"));
    }
    if p.subtitle_tracks.len() > 16 {
        return Err(Error::Limit("16 subtitle tracks".into()));
    }
    let mut tids = BTreeSet::new();
    let mut cids = BTreeSet::new();
    let mut count = 0usize;
    let mut bytes = 0usize;
    for t in &p.subtitle_tracks {
        super::validation::id(&t.id)?;
        super::validation::bounded(&t.name, 256, "subtitle track name")?;
        if !tids.insert(&t.id) {
            return Err(invalid("duplicate subtitle track identifier"));
        }
        count = count.checked_add(t.cues.len()).ok_or(Error::Overflow)?;
        if count > 4096 {
            return Err(Error::Limit("4096 subtitle cues".into()));
        }
        for c in &t.cues {
            super::validation::id(&c.id)?;
            if !cids.insert(&c.id) {
                return Err(invalid("duplicate subtitle cue identifier"));
            }
            if c.start.0 < 0 || c.end <= c.start {
                return Err(invalid(
                    "subtitle cue requires nonnegative start and end > start",
                ));
            }
            if c.text.chars().all(char::is_whitespace)
                || c.text
                    .chars()
                    .any(|c| c <= '\u{1f}' && c != '\n' && c != '\t')
            {
                return Err(invalid(
                    "subtitle text needs visible text and permits only LF/tab controls; normalize CR first",
                ));
            }
            super::validation::bounded(&c.text, 8192, "subtitle text")?;
            if c.text.split('\n').count() > 64 {
                return Err(Error::Limit("64 lines per subtitle cue".into()));
            }
            bytes = bytes.checked_add(c.text.len()).ok_or(Error::Overflow)?;
            if bytes > 4 * 1024 * 1024 {
                return Err(Error::Limit("4 MiB subtitle text".into()));
            }
            if !(8..=256).contains(&c.style.font_size)
                || c.style.outline_width > 16
                || c.style.margin > 1024
            {
                return Err(invalid(
                    "subtitle font 8..256, outline 0..16, margin 0..1024",
                ));
            }
        }
    }
    Ok(())
}
fn media_track(p: &Project, id: &str) -> Result<usize, Error> {
    p.tracks
        .iter()
        .position(|t| t.id == id)
        .ok_or_else(|| Error::NotFound(id.into()))
}
fn media_unlocked(p: &Project, t: usize) -> Result<(), Error> {
    if p.tracks[t].locked {
        Err(Error::Locked(p.tracks[t].id.clone()))
    } else {
        Ok(())
    }
}
fn shift(p: &mut Project, t: usize, from: Frame, delta: i64) -> Result<(), Error> {
    for c in &mut p.tracks[t].clips {
        if c.start >= from {
            c.start = Frame(c.start.0.checked_add(delta).ok_or(Error::Overflow)?);
        }
    }
    Ok(())
}
fn subtitle_track(p: &Project, id: &str) -> Result<usize, Error> {
    p.subtitle_tracks
        .iter()
        .position(|t| t.id == id)
        .ok_or_else(|| Error::NotFound(format!("subtitle track {id}")))
}
fn subtitle(p: &Project, id: &str) -> Result<(usize, usize), Error> {
    p.subtitle_tracks
        .iter()
        .enumerate()
        .find_map(|(t, v)| v.cues.iter().position(|c| c.id == id).map(|c| (t, c)))
        .ok_or_else(|| Error::NotFound(format!("subtitle {id}")))
}
fn unlocked(p: &Project, t: usize) -> Result<(), Error> {
    if p.subtitle_tracks[t].locked {
        Err(Error::Locked(p.subtitle_tracks[t].id.clone()))
    } else {
        Ok(())
    }
}
fn normalize(c: &mut SubtitleCue) {
    c.text = c.text.replace("\r\n", "\n").replace('\r', "\n");
}
pub(super) fn incident(p: &Project, id: &str) -> Result<(), Error> {
    if p.transitions
        .iter()
        .any(|e| e.left_clip == id || e.right_clip == id)
    {
        Err(Error::Unsupported("remove the incident transition before moving, trimming, splitting, removing, changing speed or detaching audio".into()))
    } else {
        Ok(())
    }
}
pub(super) fn run(p: &mut Project, e: Edit) -> Result<(), Error> {
    match e {
        Edit::AddTransition { transition } => {
            let (lt, l) = p
                .find_clip(&transition.left_clip)
                .ok_or_else(|| Error::NotFound(transition.left_clip.clone()))?;
            let (rt, r) = p
                .find_clip(&transition.right_clip)
                .ok_or_else(|| Error::NotFound(transition.right_clip.clone()))?;
            if lt.id != rt.id
                || l.end()? != r.start
                || transition.duration.0 < 2
                || transition.duration >= l.duration()?
                || transition.duration >= r.duration()?
            {
                return Err(invalid(
                    "add transition requires a touching chronological same-track pair and 2 <= duration < both durations",
                ));
            }
            let t = media_track(p, &lt.id)?;
            let from = r.start;
            media_unlocked(p, t)?;
            shift(p, t, from, -transition.duration.0)?;
            p.transitions.push(transition);
        }
        Edit::SetTransitionDuration {
            transition,
            duration,
        } => {
            let i = p
                .transitions
                .iter()
                .position(|e| e.id == transition)
                .ok_or_else(|| Error::NotFound(transition.clone()))?;
            let edge = &p.transitions[i];
            let (t, r) = p
                .find_clip(&edge.right_clip)
                .ok_or_else(|| Error::NotFound(edge.right_clip.clone()))?;
            let ti = media_track(p, &t.id)?;
            let from = r.start;
            media_unlocked(p, ti)?;
            if duration.0 < 2 {
                return Err(invalid("transition duration must be at least 2 frames"));
            }
            let delta = edge
                .duration
                .0
                .checked_sub(duration.0)
                .ok_or(Error::Overflow)?;
            shift(p, ti, from, delta)?;
            p.transitions[i].duration = duration;
        }
        Edit::RemoveTransition { transition } => {
            let i = p
                .transitions
                .iter()
                .position(|e| e.id == transition)
                .ok_or_else(|| Error::NotFound(transition.clone()))?;
            let edge = &p.transitions[i];
            let (t, r) = p
                .find_clip(&edge.right_clip)
                .ok_or_else(|| Error::NotFound(edge.right_clip.clone()))?;
            let ti = media_track(p, &t.id)?;
            let from = r.start;
            let delta = edge.duration.0;
            media_unlocked(p, ti)?;
            shift(p, ti, from, delta)?;
            p.transitions.remove(i);
        }
        Edit::AddSubtitleTrack { mut track, index } => {
            if index > p.subtitle_tracks.len() {
                return Err(invalid("subtitle track insertion index out of bounds"));
            }
            for c in &mut track.cues {
                normalize(c);
            }
            p.subtitle_tracks.insert(index, track);
        }
        Edit::RemoveSubtitleTrack { track } => {
            let t = subtitle_track(p, &track)?;
            unlocked(p, t)?;
            p.subtitle_tracks.remove(t);
        }
        Edit::SetSubtitleTrackFlags {
            track,
            hidden,
            locked,
        } => {
            let t = subtitle_track(p, &track)?;
            if p.subtitle_tracks[t].locked && locked && p.subtitle_tracks[t].hidden != hidden {
                return Err(Error::Locked(p.subtitle_tracks[t].id.clone()));
            }
            p.subtitle_tracks[t].hidden = hidden;
            p.subtitle_tracks[t].locked = locked;
        }
        Edit::RenameSubtitleTrack { track, name } => {
            let t = subtitle_track(p, &track)?;
            unlocked(p, t)?;
            p.subtitle_tracks[t].name = name;
        }
        Edit::ReorderSubtitleTrack { track, to } => {
            let t = subtitle_track(p, &track)?;
            unlocked(p, t)?;
            if to >= p.subtitle_tracks.len() {
                return Err(invalid("subtitle reorder index out of bounds"));
            }
            let track = p.subtitle_tracks.remove(t);
            p.subtitle_tracks.insert(to, track);
        }
        Edit::AddSubtitle { track, mut cue } => {
            let t = subtitle_track(p, &track)?;
            unlocked(p, t)?;
            normalize(&mut cue);
            p.subtitle_tracks[t].cues.push(cue);
        }
        Edit::UpdateSubtitle {
            cue,
            mut replacement,
        } => {
            let (t, c) = subtitle(p, &cue)?;
            unlocked(p, t)?;
            if replacement.id != cue {
                return Err(invalid("subtitle update must preserve cue identifier"));
            }
            normalize(&mut replacement);
            p.subtitle_tracks[t].cues[c] = replacement;
        }
        Edit::RemoveSubtitle { cue } => {
            let (t, c) = subtitle(p, &cue)?;
            unlocked(p, t)?;
            p.subtitle_tracks[t].cues.remove(c);
        }
        Edit::SplitSubtitle { cue, at, right_id } => {
            let (t, c) = subtitle(p, &cue)?;
            unlocked(p, t)?;
            let old = &p.subtitle_tracks[t].cues[c];
            if at <= old.start || at >= old.end {
                return Err(invalid("subtitle split must be strictly inside cue"));
            }
            let mut right = old.clone();
            right.id = right_id;
            right.start = at;
            p.subtitle_tracks[t].cues[c].end = at;
            p.subtitle_tracks[t].cues.insert(c + 1, right);
        }
        Edit::ImportSubtitles { track, mut cues } => {
            let t = subtitle_track(p, &track)?;
            unlocked(p, t)?;
            for c in &mut cues {
                normalize(c);
            }
            p.subtitle_tracks[t].cues.extend(cues);
        }
        _ => return Err(invalid("not an extras edit")),
    }
    Ok(())
}
