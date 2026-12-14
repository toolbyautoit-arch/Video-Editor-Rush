use crate::timeline::{Frame, Project};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub track_id: String,
    pub cue_id: String,
    pub start: Frame,
    pub end: Frame,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Query exceeds 1024 Unicode characters.")]
    QueryTooLong { limit: usize, actual: usize },
    #[error(transparent)]
    Project(#[from] crate::timeline::Error),
}

pub fn find(project: &Project, query: &str, match_case: bool) -> Result<Vec<Match>, Error> {
    const LIMIT: usize = 1024;
    let actual = query.chars().count();
    if actual > LIMIT {
        return Err(Error::QueryTooLong {
            limit: LIMIT,
            actual,
        });
    }
    crate::timeline::validate(project)?;
    if query.is_empty() {
        return Ok(Vec::new());
    }

    let lowercase_query = (!match_case).then(|| query.to_lowercase());
    let needle = lowercase_query.as_deref().unwrap_or(query);
    let mut matching = Vec::new();
    for (track_index, track) in project.subtitle_tracks.iter().enumerate() {
        for (cue_index, cue) in track.cues.iter().enumerate() {
            let matches = if match_case {
                cue.text.contains(needle)
            } else {
                cue.text.to_lowercase().contains(needle)
            };
            if matches {
                matching.push((track_index, cue_index, track, cue));
            }
        }
    }
    matching.sort_by_key(|(track_index, cue_index, _, cue)| (cue.start, *track_index, *cue_index));
    Ok(matching
        .into_iter()
        .map(|(_, _, track, cue)| Match {
            track_id: track.id.clone(),
            cue_id: cue.id.clone(),
            start: cue.start,
            end: cue.end,
        })
        .collect())
}
