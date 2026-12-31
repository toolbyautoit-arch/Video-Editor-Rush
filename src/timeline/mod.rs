//! Canonical, immutable multitrack project domain. Source positions use the project frame grid.
pub use crate::domain::{AssetId, AudioInfo, Frame, Rate, VideoInfo};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("invalid timeline: {0}")]
    Invalid(String),
    #[error("timeline arithmetic overflow")]
    Overflow,
    #[error("not found: {0}")]
    NotFound(String),
    #[error("track is locked: {0}")]
    Locked(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("resource limit exceeded: {0}")]
    Limit(String),
}
impl From<crate::domain::DomainError> for Error {
    fn from(value: crate::domain::DomainError) -> Self {
        Self::Invalid(value.to_string())
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rate,
    pub sample_rate: u32,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub path: PathBuf,
    pub duration: Frame,
    pub duration_rate: Rate,
    pub video: Option<VideoInfo>,
    pub audio: Option<AudioInfo>,
    #[serde(default)]
    pub still_image: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub hidden: bool,
    pub locked: bool,
    pub clips: Vec<Clip>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SourceFrame {
    pub num: i64,
    pub den: u32,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub asset_id: AssetId,
    pub start: Frame,
    pub in_frame: SourceFrame,
    pub out_frame: SourceFrame,
    pub speed: Rate,
    pub effects: Effects,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub profile: Profile,
    pub assets: BTreeMap<AssetId, Asset>,
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_ranges: BTreeMap<AssetId, SourceRange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_bins: Vec<MediaBin>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub asset_bins: BTreeMap<AssetId, String>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<Transition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtitle_tracks: Vec<SubtitleTrack>,
    #[serde(default)]
    pub notes: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TransitionKind {
    Crossfade,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub id: String,
    pub left_clip: String,
    pub right_clip: String,
    pub duration: Frame,
    pub kind: TransitionKind,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransitionWindow {
    pub start: Frame,
    pub end: Frame,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TextFont {
    #[default]
    Sans,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TextAnchor {
    #[default]
    BottomCenter,
    Center,
    TopCenter,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub font: TextFont,
    pub font_size: u32,
    pub color: [u8; 4],
    pub outline_color: [u8; 4],
    pub outline_width: u32,
    pub anchor: TextAnchor,
    pub margin: u32,
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: TextFont::Sans,
            font_size: 36,
            color: [255, 255, 255, 255],
            outline_color: [0, 0, 0, 255],
            outline_width: 2,
            anchor: TextAnchor::BottomCenter,
            margin: 24,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubtitleCue {
    pub id: String,
    pub start: Frame,
    pub end: Frame,
    pub text: String,
    #[serde(default)]
    pub style: TextStyle,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub id: String,
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
    pub cues: Vec<SubtitleCue>,
}
impl SubtitleTrack {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            hidden: false,
            locked: false,
            cues: vec![],
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub at: Frame,
    pub label: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Interpolation {
    Hold,
    Linear,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub at: Frame,
    pub value: i32,
    pub interpolation: Interpolation,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Scalar {
    pub value: i32,
    pub keys: Vec<Keyframe>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Property {
    Opacity,
    Volume,
    PositionX,
    PositionY,
    Scale,
    Rotation,
    Brightness,
    Contrast,
    Saturation,
}
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Effects {
    pub enabled: bool,
    /// Clip-level routing; bypassing effects does not restore detached audio.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub audio_muted: bool,
    pub offset: Frame,
    pub length: Frame,
    pub opacity: Scalar,
    pub volume: Scalar,
    pub x: Scalar,
    pub y: Scalar,
    pub scale: Scalar,
    pub rotation: Scalar,
    pub brightness: Scalar,
    pub contrast: Scalar,
    pub saturation: Scalar,
    pub fade_in: Frame,
    pub fade_out: Frame,
    pub crop: Crop,
    pub grayscale: bool,
    pub sepia: bool,
    pub blur: u32,
    pub sharpen: i32,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    AddMediaBin {
        bin: MediaBin,
    },
    RenameMediaBin {
        bin: String,
        name: String,
    },
    RemoveMediaBin {
        bin: String,
    },
    SetAssetBin {
        asset_id: AssetId,
        bin: Option<String>,
    },
    SetSourceRange {
        asset_id: AssetId,
        range: Option<SourceRange>,
    },
    AddTransition {
        transition: Transition,
    },
    SetTransitionDuration {
        transition: String,
        duration: Frame,
    },
    RemoveTransition {
        transition: String,
    },
    AddSubtitleTrack {
        track: SubtitleTrack,
        index: usize,
    },
    RemoveSubtitleTrack {
        track: String,
    },
    SetSubtitleTrackFlags {
        track: String,
        hidden: bool,
        locked: bool,
    },
    RenameSubtitleTrack {
        track: String,
        name: String,
    },
    ReorderSubtitleTrack {
        track: String,
        to: usize,
    },
    AddSubtitle {
        track: String,
        cue: SubtitleCue,
    },
    UpdateSubtitle {
        cue: String,
        replacement: SubtitleCue,
    },
    RemoveSubtitle {
        cue: String,
    },
    SplitSubtitle {
        cue: String,
        at: Frame,
        right_id: String,
    },
    ImportSubtitles {
        track: String,
        cues: Vec<SubtitleCue>,
    },
    AddTrack {
        track: Track,
        index: usize,
    },
    RemoveTrack {
        track: String,
    },
    RemoveTrackWithContents {
        track: String,
    },
    ReorderTrack {
        track: String,
        to: usize,
    },
    SetTrackFlags {
        track: String,
        muted: bool,
        hidden: bool,
        locked: bool,
    },
    RenameTrack {
        track: String,
        name: String,
    },
    Insert {
        track: String,
        clip: Clip,
    },
    /// Insert at `clip.start`, filling the available gap before rippling the
    /// destination. `split_id` is required only when splitting a straddling clip.
    Paste {
        track: String,
        clip: Clip,
        source_kind: TrackKind,
        split_id: Option<String>,
    },
    /// Insert a sequence contiguously in the given order, making room just once.
    PasteClips {
        track: String,
        at: Frame,
        clips: Vec<Clip>,
        source_kind: TrackKind,
        split_id: Option<String>,
    },
    /// Lift a selection from one track without shifting any other clips.
    LiftClips {
        track: String,
        clips: Vec<String>,
    },
    /// Remove a selection from one track and close only the removed intervals.
    RippleDeleteClips {
        track: String,
        clips: Vec<String>,
    },
    Move {
        clip: String,
        track: String,
        start: Frame,
    },
    /// Move a selection rigidly, with its earliest clip at `start`. A drop
    /// at the origin can insert the group before occupied material.
    MoveClips {
        track: String,
        clips: Vec<String>,
        destination: String,
        start: Frame,
    },
    Split {
        clip: String,
        at: Frame,
        right_id: String,
    },
    DetachAudio {
        clip: String,
        track_id: String,
        audio_id: String,
    },
    /// Keep the video clips in place and route their sound to an existing
    /// audio track. Each pair names a source clip and a fresh audio clip.
    DetachAudioToTrack {
        track: String,
        clips: Vec<(String, String)>,
        destination: String,
        start: Frame,
    },
    Trim {
        clip: String,
        in_frame: SourceFrame,
        out_frame: SourceFrame,
        ripple: bool,
    },
    Remove {
        clip: String,
        ripple: bool,
    },
    SetSpeed {
        clip: String,
        speed: Rate,
        ripple: bool,
    },
    SetEffects {
        clip: String,
        effects: Effects,
    },
    SetProfile {
        profile: Profile,
    },
    SetNotes {
        notes: String,
    },
    AddMarker {
        marker: Marker,
    },
    UpdateMarker {
        index: usize,
        replacement: Marker,
    },
    RemoveMarker {
        index: usize,
    },
    Batch(Vec<Edit>),
}

mod edit;
mod effects;
mod extras;
mod media_bins;
mod model;
mod profile_match;
pub use media_bins::MediaBin;
pub use profile_match::{profile_can_change_frame_rate, profile_from_source};
mod source_range;
mod validation;
pub use edit::apply;
pub use source_range::SourceRange;
pub use validation::validate;
