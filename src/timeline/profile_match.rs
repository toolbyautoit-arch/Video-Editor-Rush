use super::{Asset, Error, Profile, Project, model::invalid, validation};

/// Whether changing the project frame grid cannot reinterpret any stored edit time.
/// Catalog assets retain their native duration/rate metadata and do not freeze FPS.
/// Empty media/subtitle tracks are safe, including hidden or locked tracks.
pub fn profile_can_change_frame_rate(project: &Project) -> bool {
    project.tracks.iter().all(|track| track.clips.is_empty())
        && project
            .subtitle_tracks
            .iter()
            .all(|track| track.cues.is_empty())
        && project.markers.is_empty()
        && project.transitions.is_empty()
        && project.source_ranges.is_empty()
}

/// Propose the full profile of one explicitly selected moving-video reference.
///
/// No geometry/FPS rounding, source selection, or project mutation is performed.
/// Callers applying the proposal to a time-bearing project must keep its current
/// FPS (geometry-only matching) unless explicit retiming is implemented.
pub fn profile_from_source(asset: &Asset, current: &Profile) -> Result<Profile, Error> {
    if asset.still_image {
        return Err(invalid("source profile matching requires non-still video"));
    }
    let video = asset
        .video
        .as_ref()
        .ok_or_else(|| invalid("source profile matching requires non-still video"))?;
    let profile = Profile {
        width: video.width,
        height: video.height,
        frame_rate: video.frame_rate,
        sample_rate: current.sample_rate,
    };
    validation::profile(&profile)?;
    Ok(profile)
}
