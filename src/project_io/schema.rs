use crate::domain::Project;
use serde::{Deserialize, Serialize};

use super::{ProjectIoError, Result};

pub(super) const SCHEMA_VERSION: u64 = 1;

#[derive(Serialize)]
struct SavedProject<'a> {
    schema_version: u64,
    project: &'a Project,
}

#[derive(Deserialize)]
struct Envelope {
    schema_version: u64,
    project: serde_json::Value,
}

pub(super) fn encode(project: &Project) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&SavedProject {
        schema_version: SCHEMA_VERSION,
        project,
    })?)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Project> {
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    // Dispatch before decoding the domain payload: a future format may have
    // entirely different fields. Add explicit migrations here, never guess.
    match envelope.schema_version {
        SCHEMA_VERSION => Ok(serde_json::from_value(envelope.project)?),
        found => Err(ProjectIoError::UnsupportedVersion {
            found,
            supported: SCHEMA_VERSION,
        }),
    }
}
