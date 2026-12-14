use super::model::{invalid, source_valid};
use super::*;
use std::collections::BTreeSet;

pub(super) const MAX_TRACKS: usize = 128;
pub(super) const MAX_CLIPS: usize = 16_384;

pub(super) fn bounded(value: &str, max: usize, what: &str) -> Result<(), Error> {
    if value.chars().count() > max {
        return Err(Error::Limit(format!("{what} exceeds {max} characters")));
    }
    Ok(())
}
pub(super) fn id(value: &str) -> Result<(), Error> {
    bounded(value, 128, "identifier")?;
    if value.trim().is_empty() {
        return Err(invalid("identifier is empty"));
    }
    Ok(())
}
pub(super) fn profile(p: &Profile) -> Result<(), Error> {
    p.frame_rate.validate()?;
    if p.width < 16
        || p.width > 4096
        || p.height < 16
        || p.height > 4096
        || !p.width.is_multiple_of(2)
        || !p.height.is_multiple_of(2)
        || p.sample_rate != 48000
        || p.frame_rate.num < p.frame_rate.den
        || u64::from(p.frame_rate.num) > 120 * u64::from(p.frame_rate.den)
    {
        return Err(invalid(
            "profile requires even 16..4096 dimensions, fps 1..120 and sample rate 48000",
        ));
    }
    Ok(())
}
fn scalar(s: &Scalar, min: i32, max: i32, length: Frame) -> Result<(), Error> {
    if s.keys.len() > 256 {
        return Err(Error::Limit("256 keys per scalar".into()));
    }
    if !(min..=max).contains(&s.value)
        || s.keys
            .iter()
            .any(|k| k.at.0 < 0 || k.at > length || !(min..=max).contains(&k.value))
        || s.keys.windows(2).any(|p| p[0].at >= p[1].at)
    {
        return Err(invalid(
            "scalar value or keyframe outside bounds / unordered keys",
        ));
    }
    Ok(())
}
fn visual_neutral(e: &Effects) -> bool {
    let constant = |s: &Scalar, v| s.value == v && s.keys.iter().all(|k| k.value == v);
    constant(&e.opacity, 1_000_000)
        && constant(&e.x, 0)
        && constant(&e.y, 0)
        && constant(&e.scale, 1_000_000)
        && constant(&e.rotation, 0)
        && constant(&e.brightness, 0)
        && constant(&e.contrast, 1_000_000)
        && constant(&e.saturation, 1_000_000)
        && e.crop == Crop::default()
        && !e.grayscale
        && !e.sepia
        && e.blur == 0
        && e.sharpen == 0
}
fn effects(e: &Effects, a: &Asset, kind: TrackKind) -> Result<(), Error> {
    if e.length.0 <= 0
        || e.offset.0 < 0
        || e.fade_in.0 < 0
        || e.fade_out.0 < 0
        || i128::from(e.fade_in.0) + i128::from(e.fade_out.0) > i128::from(e.length.0)
    {
        return Err(invalid("effect length, offset or fades invalid"));
    }
    for (s, min, max) in [
        (&e.opacity, 0, 1_000_000),
        (&e.volume, -96000, 24000),
        (&e.x, -16384, 16384),
        (&e.y, -16384, 16384),
        (&e.scale, 10000, 4_000_000),
        (&e.rotation, -360000, 360000),
        (&e.brightness, -1_000_000, 1_000_000),
        (&e.contrast, 0, 4_000_000),
        (&e.saturation, 0, 4_000_000),
    ] {
        scalar(s, min, max, e.length)?;
    }
    if e.blur > 64 || !(0..=5000).contains(&e.sharpen) {
        return Err(invalid("blur or sharpen outside bounds"));
    }
    if let Some(video) = &a.video
        && (u64::from(e.crop.left) + u64::from(e.crop.right) >= u64::from(video.width)
            || u64::from(e.crop.top) + u64::from(e.crop.bottom) >= u64::from(video.height))
    {
        return Err(invalid("crop removes full video dimensions"));
    }
    if (kind == TrackKind::Audio || a.video.is_none()) && !visual_neutral(e) {
        return Err(Error::Unsupported(
            "visual effects on audio-only clips/tracks".into(),
        ));
    }
    Ok(())
}
pub fn validate(p: &Project) -> Result<(), Error> {
    profile(&p.profile)?;
    if p.tracks.len() > MAX_TRACKS || p.assets.len() > 4096 || p.markers.len() > 4096 {
        return Err(Error::Limit("128 tracks, 4096 assets/markers".into()));
    }
    bounded(&p.notes, 65536, "notes")?;
    for m in &p.markers {
        if m.at.0 < 0 {
            return Err(invalid("marker position must be nonnegative"));
        }
        bounded(&m.label, 1024, "marker label")?;
    }
    for (asset_id, a) in &p.assets {
        id(asset_id.as_str())?;
        if a.path.as_os_str().is_empty() || a.path.as_os_str().len() > 32768 {
            return Err(invalid("asset path empty or too long"));
        }
        // Stored paths are portable, project-relative descendants. Filesystem resolution is an I/O concern.
        let path = a.path.to_string_lossy();
        if path.starts_with(['/', '\\'])
            || a.path.is_absolute()
            || path
                .split(['/', '\\'])
                .any(|s| s == ".." || s.contains(':') || s.contains('\0'))
        {
            return Err(invalid(
                "asset path must be relative without traversal, protocol, drive or ADS",
            ));
        }
        if a.duration.0 <= 0
            || a.video.is_none() && a.audio.is_none()
            || a.still_image && a.video.is_none()
        {
            return Err(invalid("asset needs positive duration and a real stream"));
        }
        a.duration_rate.validate()?;
        a.duration_at(p.profile.frame_rate)?;
        if let Some(v) = &a.video {
            if v.width == 0
                || v.height == 0
                || v.width > 16384
                || v.height > 16384
                || v.stream_index > 4095
            {
                return Err(invalid("invalid video metadata"));
            }
            v.frame_rate.validate()?;
            v.time_base.validate()?;
        }
        if let Some(a) = &a.audio {
            if a.sample_rate == 0
                || a.sample_rate > 384000
                || a.channels == 0
                || a.channels > 64
                || a.stream_index > 4095
                || a.codec.trim().is_empty()
            {
                return Err(invalid("invalid audio metadata"));
            }
            bounded(&a.codec, 128, "audio codec")?;
            a.time_base.validate()?;
        }
    }
    super::source_range::validate(p)?;
    super::media_bins::validate(p)?;
    let mut tids = BTreeSet::new();
    let mut cids = BTreeSet::new();
    let mut count = 0usize;
    for t in &p.tracks {
        id(&t.id)?;
        bounded(&t.name, 256, "track name")?;
        if !tids.insert(&t.id) {
            return Err(invalid("duplicate track identifier"));
        }
        count = count.checked_add(t.clips.len()).ok_or(Error::Overflow)?;
        if count > MAX_CLIPS {
            return Err(Error::Limit("16384 clips".into()));
        }
        for c in &t.clips {
            id(&c.id)?;
            if !cids.insert(&c.id) {
                return Err(invalid("duplicate clip identifier"));
            }
            source_valid(c.in_frame)?;
            source_valid(c.out_frame)?;
            let a = p
                .assets
                .get(&c.asset_id)
                .ok_or_else(|| Error::NotFound(format!("asset {}", c.asset_id)))?;
            if t.kind == TrackKind::Audio && a.audio.is_none() {
                return Err(invalid("audio track requires audio stream"));
            }
            let duration = a.duration_at(p.profile.frame_rate)?;
            if i128::from(c.out_frame.num) > i128::from(duration.0) * i128::from(c.out_frame.den) {
                return Err(invalid("clip source exceeds asset duration"));
            }
            c.end()?;
            effects(&c.effects, a, t.kind)?;
        }
    }
    super::extras::validate_extras(p)?;
    p.duration()?;
    Ok(())
}
