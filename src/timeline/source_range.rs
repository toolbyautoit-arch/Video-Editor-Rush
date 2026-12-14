use super::model::{difference, invalid, mul, source_valid};
use super::*;
/// Exact half-open source bounds on the project's frame grid, not native media frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SourceRange {
    pub in_frame: SourceFrame,
    pub out_frame: SourceFrame,
}
fn full(project: &Project, asset: &AssetId) -> Result<SourceRange, Error> {
    let a = project
        .assets
        .get(asset)
        .ok_or_else(|| Error::NotFound(format!("asset {asset}")))?;
    Ok(SourceRange {
        in_frame: SourceFrame::integer(0),
        out_frame: SourceFrame::integer(a.duration_at(project.profile.frame_rate)?.0),
    })
}
fn bounds(range: SourceRange, full: SourceRange) -> Result<(), Error> {
    source_valid(range.in_frame)?;
    source_valid(range.out_frame)?;
    let (length, _) = difference(range.out_frame, range.in_frame)?;
    if length <= 0
        || i128::from(range.out_frame.num)
            > mul(
                i128::from(full.out_frame.num),
                i128::from(range.out_frame.den),
            )?
    {
        return Err(invalid(
            "source range must satisfy 0 <= In < Out <= asset duration",
        ));
    }
    Ok(())
}
impl Project {
    /// Effective source bounds; missing entries mean the complete project-grid asset duration.
    pub fn source_range(&self, asset: &AssetId) -> Result<SourceRange, Error> {
        let complete = full(self, asset)?;
        let range = self.source_ranges.get(asset).copied().unwrap_or(complete);
        bounds(range, complete)?;
        Ok(range)
    }
}
pub(super) fn set(
    project: &mut Project,
    asset: AssetId,
    range: Option<SourceRange>,
) -> Result<(), Error> {
    let complete = full(project, &asset)?;
    if let Some(range) = range {
        bounds(range, complete)?;
        if range != complete {
            project.source_ranges.insert(asset, range);
            return Ok(());
        }
    }
    project.source_ranges.remove(&asset);
    Ok(())
}
pub(super) fn validate(project: &Project) -> Result<(), Error> {
    // Every key must exist, so cardinality is inherently bounded by the asset limit.
    for asset in project.source_ranges.keys() {
        project.source_range(asset)?;
    }
    Ok(())
}
