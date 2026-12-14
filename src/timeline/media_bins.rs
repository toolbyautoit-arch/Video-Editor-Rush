use super::model::invalid;
use super::validation::{bounded, id};
use super::*;
use std::collections::BTreeSet;

/// A persistent, flat catalog bin. Membership lives in `Project::asset_bins`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MediaBin {
    pub id: String,
    pub name: String,
}

impl Project {
    pub fn media_bin(&self, bin: &str) -> Option<&MediaBin> {
        self.media_bins.iter().find(|b| b.id == bin)
    }

    /// Missing membership means Unfiled; unknown assets or dangling bins are errors.
    pub fn asset_bin(&self, asset: &AssetId) -> Result<Option<&MediaBin>, Error> {
        if !self.assets.contains_key(asset) {
            return Err(Error::NotFound(format!("asset {asset}")));
        }
        self.asset_bins
            .get(asset)
            .map(|bin| {
                self.media_bin(bin)
                    .ok_or_else(|| Error::NotFound(format!("bin {bin}")))
            })
            .transpose()
    }
}

fn name(value: &str) -> Result<(), Error> {
    bounded(value, 128, "bin name")?;
    if value.is_empty() || value != value.trim() || value.chars().any(char::is_control) {
        return Err(invalid(
            "bin name must be trimmed, nonblank and contain no controls",
        ));
    }
    Ok(())
}

pub(super) fn validate(p: &Project) -> Result<(), Error> {
    if p.media_bins.len() > 128 || p.asset_bins.len() > 4096 {
        return Err(Error::Limit("128 bins, 4096 bin memberships".into()));
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for bin in &p.media_bins {
        id(&bin.id)?;
        name(&bin.name)?;
        if !ids.insert(&bin.id) || !names.insert(&bin.name) {
            return Err(invalid("duplicate bin identifier or name"));
        }
    }
    for asset in p.asset_bins.keys() {
        p.asset_bin(asset)?;
    }
    Ok(())
}

fn index(p: &Project, bin: &str) -> Result<usize, Error> {
    p.media_bins
        .iter()
        .position(|b| b.id == bin)
        .ok_or_else(|| Error::NotFound(format!("bin {bin}")))
}

pub(super) fn run(p: &mut Project, edit: Edit) -> Result<(), Error> {
    match edit {
        Edit::AddMediaBin { mut bin } => {
            bin.name = bin.name.trim().to_owned();
            p.media_bins.push(bin);
        }
        Edit::RenameMediaBin { bin, name } => {
            let i = index(p, &bin)?;
            p.media_bins[i].name = name.trim().to_owned();
        }
        Edit::RemoveMediaBin { bin } => {
            let i = index(p, &bin)?;
            p.media_bins.remove(i);
            p.asset_bins.retain(|_, member| member != &bin);
        }
        Edit::SetAssetBin { asset_id, bin } => {
            if !p.assets.contains_key(&asset_id) {
                return Err(Error::NotFound(format!("asset {asset_id}")));
            }
            if let Some(bin) = bin {
                index(p, &bin)?;
                p.asset_bins.insert(asset_id, bin);
            } else {
                p.asset_bins.remove(&asset_id);
            }
        }
        _ => unreachable!("only bin edits are routed here"),
    }
    validate(p)
}
