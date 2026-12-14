mod edit;
mod media;
mod project;
mod time;

pub use edit::{Edit, apply};
pub use media::{AssetId, AudioInfo, MediaAsset, MediaInfo, VideoInfo};
pub use project::{AssetCatalog, AudioProfile, Clip, Project, ProjectProfile, Track, validate};
pub use time::{Frame, Rate};

use std::path::PathBuf;

use thiserror::Error;

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum DomainError {
    #[error("invalid frame rate {num}/{den}; rates must be positive and reduced")]
    InvalidRate { num: u32, den: u32 },
    #[error("frame arithmetic overflow")]
    FrameOverflow,
    #[error("invalid or empty asset identifier")]
    InvalidAssetId,
    #[error("unknown asset: {0}")]
    UnknownAsset(AssetId),
    #[error("asset {asset_id} has an invalid project-relative path: {path}")]
    InvalidAssetPath { asset_id: AssetId, path: PathBuf },
    #[error("asset metadata is invalid for {asset_id}")]
    InvalidMediaMetadata { asset_id: AssetId },
    #[error("clip range [{in_frame}, {out_frame}) is invalid")]
    InvalidClipRange { in_frame: i64, out_frame: i64 },
    #[error("split position {at} is not inside a clip")]
    InvalidSplit { at: i64 },
    #[error("clip index {index} is outside track length {len}")]
    ClipIndexOutOfBounds { index: usize, len: usize },
    #[error("project profile is unsupported")]
    UnsupportedProfile,
}
