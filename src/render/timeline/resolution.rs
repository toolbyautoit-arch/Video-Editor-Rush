//! Pure export-only geometry selection. The document and its time grid remain unchanged.
use crate::{
    render::RenderError,
    timeline::{AssetId, Project, validate},
};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExportResolution {
    Project,
    Source(AssetId),
}

/// Distinct used moving-video references, independent of track flags and ordering.
/// Geometry validity is checked at preparation, not discovery, so invalid sources
/// remain explicit choices rather than silently falling back to project geometry.
pub fn export_source_candidates(project: &Project) -> Vec<AssetId> {
    project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .filter(|clip| {
            project
                .assets
                .get(&clip.asset_id)
                .is_some_and(|asset| asset.video.is_some() && !asset.still_image)
        })
        .map(|clip| clip.asset_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Prepare a validated snapshot before compilation, without filesystem or worker I/O.
/// Source-native FPS is deliberately not copied: edits stay on the project grid.
pub fn project_for_export(
    project: &Project,
    resolution: &ExportResolution,
) -> Result<Project, RenderError> {
    let mut prepared = project.clone();
    if let ExportResolution::Source(id) = resolution {
        if !export_source_candidates(project).contains(id) {
            return Err(RenderError::Invalid(format!(
                "export source {id} is not a referenced moving-video asset"
            )));
        }
        let video = project
            .assets
            .get(id)
            .and_then(|asset| asset.video.as_ref())
            .ok_or_else(|| {
                RenderError::Invalid(format!("export source {id} has no video metadata"))
            })?;
        prepared.profile.width = video.width;
        prepared.profile.height = video.height;
    }
    validate(&prepared).map_err(|error| RenderError::Invalid(error.to_string()))?;
    Ok(prepared)
}
