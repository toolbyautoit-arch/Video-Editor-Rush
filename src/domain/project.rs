use std::{
    collections::BTreeMap,
    path::{Component, Path},
};

use serde::{Deserialize, Serialize};

use super::{AssetId, DomainError, Frame, MediaAsset, Rate};

pub type AssetCatalog = BTreeMap<AssetId, MediaAsset>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub asset_id: AssetId,
    pub in_frame: Frame,
    pub out_frame: Frame,
}

impl Clip {
    pub fn duration(&self) -> Result<Frame, DomainError> {
        self.out_frame.checked_sub(self.in_frame)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn duration(&self) -> Result<Frame, DomainError> {
        self.clips
            .iter()
            .try_fold(Frame(0), |sum, clip| sum.checked_add(clip.duration()?))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AudioProfile {
    pub codec: String,
    pub channels: u32,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectProfile {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rate,
    pub pixel_format: String,
    pub audio: AudioProfile,
}

impl Default for ProjectProfile {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            frame_rate: Rate { num: 30, den: 1 },
            pixel_format: "yuv420p".into(),
            audio: AudioProfile {
                codec: "aac".into(),
                channels: 2,
                sample_rate: 48_000,
            },
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub profile: ProjectProfile,
    pub assets: AssetCatalog,
    pub track: Track,
}

impl Project {
    pub fn duration(&self) -> Result<Frame, DomainError> {
        self.track.duration()
    }
}

pub(crate) fn validate_relative_path(asset_id: &AssetId, path: &Path) -> Result<(), DomainError> {
    let value = path.to_string_lossy();
    let invalid = || DomainError::InvalidAssetPath {
        asset_id: asset_id.clone(),
        path: path.to_path_buf(),
    };
    if value.is_empty() || value.starts_with(['/', '\\']) {
        return Err(invalid());
    }
    // Check both separator styles on every component. Colons can introduce a
    // Windows drive-relative prefix (even after a parent) or an NTFS ADS name.
    if value
        .split(['/', '\\'])
        .any(|part| part == ".." || part.contains(':'))
    {
        return Err(invalid());
    }
    if path.is_absolute() {
        return Err(invalid());
    }
    for component in path.components() {
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(invalid());
            }
            Component::CurDir => {}
            Component::Normal(_) => {}
        }
    }
    Ok(())
}

pub fn validate(project: &Project) -> Result<(), DomainError> {
    if project.profile != ProjectProfile::default() {
        return Err(DomainError::UnsupportedProfile);
    }
    for (asset_id, asset) in &project.assets {
        validate_relative_path(asset_id, &asset.path)?;
        let info = &asset.info;
        if info.duration.0 <= 0 || info.video.width == 0 || info.video.height == 0 {
            return Err(DomainError::InvalidMediaMetadata {
                asset_id: asset_id.clone(),
            });
        }
        info.video.frame_rate.validate()?;
        info.video.time_base.validate()?;
        if let Some(audio) = &info.audio {
            if audio.sample_rate == 0 || audio.channels == 0 || audio.codec.trim().is_empty() {
                return Err(DomainError::InvalidMediaMetadata {
                    asset_id: asset_id.clone(),
                });
            }
            audio.time_base.validate()?;
        }
        info.duration_at(project.profile.frame_rate)?;
    }
    for clip in &project.track.clips {
        let asset = project
            .assets
            .get(&clip.asset_id)
            .ok_or_else(|| DomainError::UnknownAsset(clip.asset_id.clone()))?;
        if clip.in_frame.0 < 0 || clip.out_frame <= clip.in_frame {
            return Err(DomainError::InvalidClipRange {
                in_frame: clip.in_frame.0,
                out_frame: clip.out_frame.0,
            });
        }
        if clip.out_frame > asset.info.duration_at(project.profile.frame_rate)? {
            return Err(DomainError::InvalidClipRange {
                in_frame: clip.in_frame.0,
                out_frame: clip.out_frame.0,
            });
        }
    }
    project.duration()?;
    Ok(())
}
