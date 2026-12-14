use super::{AssetId, DomainError, Frame, Project, validate};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Edit {
    Append {
        asset_id: AssetId,
        in_frame: Frame,
        out_frame: Frame,
    },
    Split {
        at: Frame,
    },
    Trim {
        clip: usize,
        in_frame: Frame,
        out_frame: Frame,
    },
    Reorder {
        from: usize,
        to: usize,
    },
    RippleDelete {
        clip: usize,
    },
}

pub fn apply(project: &Project, edit: Edit) -> Result<Project, DomainError> {
    validate(project)?;
    let mut updated = project.clone();
    match edit {
        Edit::Append {
            asset_id,
            in_frame,
            out_frame,
        } => {
            let asset = project
                .assets
                .get(&asset_id)
                .ok_or_else(|| DomainError::UnknownAsset(asset_id.clone()))?;
            validate_range(
                in_frame,
                out_frame,
                asset.info.duration_at(project.profile.frame_rate)?,
            )?;
            updated.track.clips.push(super::Clip {
                asset_id,
                in_frame,
                out_frame,
            });
        }
        Edit::Split { at } => {
            let mut position = Frame(0);
            let mut target = None;
            for (index, clip) in project.track.clips.iter().enumerate() {
                let end = position.checked_add(clip.duration()?)?;
                if at > position && at < end {
                    target = Some((index, position));
                    break;
                }
                position = end;
            }
            let (index, clip_start) = target.ok_or(DomainError::InvalidSplit { at: at.0 })?;
            let source_split = project.track.clips[index]
                .in_frame
                .checked_add(at.checked_sub(clip_start)?)?;
            let right = super::Clip {
                asset_id: project.track.clips[index].asset_id.clone(),
                in_frame: source_split,
                out_frame: project.track.clips[index].out_frame,
            };
            updated.track.clips[index].out_frame = source_split;
            updated.track.clips.insert(index + 1, right);
        }
        Edit::Trim {
            clip,
            in_frame,
            out_frame,
        } => {
            let target = get_clip_mut(&mut updated, clip)?;
            let maximum = project.assets[&target.asset_id]
                .info
                .duration_at(project.profile.frame_rate)?;
            validate_range(in_frame, out_frame, maximum)?;
            target.in_frame = in_frame;
            target.out_frame = out_frame;
        }
        Edit::Reorder { from, to } => {
            let length = updated.track.clips.len();
            if from >= length {
                return Err(DomainError::ClipIndexOutOfBounds {
                    index: from,
                    len: length,
                });
            }
            if to >= length {
                return Err(DomainError::ClipIndexOutOfBounds {
                    index: to,
                    len: length,
                });
            }
            let clip = updated.track.clips.remove(from);
            updated.track.clips.insert(to, clip);
        }
        Edit::RippleDelete { clip } => {
            let length = updated.track.clips.len();
            if clip >= length {
                return Err(DomainError::ClipIndexOutOfBounds {
                    index: clip,
                    len: length,
                });
            }
            updated.track.clips.remove(clip);
        }
    }
    validate(&updated)?;
    Ok(updated)
}

fn get_clip_mut(project: &mut Project, index: usize) -> Result<&mut super::Clip, DomainError> {
    let len = project.track.clips.len();
    project
        .track
        .clips
        .get_mut(index)
        .ok_or(DomainError::ClipIndexOutOfBounds { index, len })
}

fn validate_range(in_frame: Frame, out_frame: Frame, maximum: Frame) -> Result<(), DomainError> {
    if in_frame.0 < 0 || out_frame <= in_frame || out_frame > maximum {
        return Err(DomainError::InvalidClipRange {
            in_frame: in_frame.0,
            out_frame: out_frame.0,
        });
    }
    Ok(())
}
