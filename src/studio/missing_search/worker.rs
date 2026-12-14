use super::super::relink::{checked_probe_path, compatible};
use super::*;
use crate::document_io::search::{self, Observation};
use std::collections::{BTreeSet, HashMap};

fn basename(path: &Path) -> Outcome<&str> {
    path.to_str()
        .and_then(|text| text.rsplit(['/', '\\']).find(|part| !part.is_empty()))
        .ok_or_else(|| format!("invalid media basename: {}", path.display()))
}
fn name_index(files: Vec<PathBuf>) -> Outcome<HashMap<String, Vec<PathBuf>>> {
    let mut index: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for path in files {
        index
            .entry(basename(&path)?.to_owned())
            .or_default()
            .push(path);
    }
    Ok(index)
}
// Always inspect cancellation after an operation, even when that operation
// failed: an observed cancellation/obsolete request owns the final error.
fn guarded<T>(
    check: &impl Fn() -> Outcome<()>,
    operation: impl FnOnce() -> Outcome<T>,
) -> Outcome<T> {
    check()?;
    let result = operation();
    check()?;
    result
}
fn unavailable_ids(project: &Project, missing: &[document_io::MissingMedia]) -> BTreeSet<AssetId> {
    let paths: BTreeSet<_> = missing.iter().map(|m| &m.stored_path).collect();
    project
        .assets
        .iter()
        .filter_map(|(id, asset)| paths.contains(&asset.path).then_some(id.clone()))
        .collect()
}
// The child module must expose this to Studio for the parent's re-export.
pub(in crate::studio) fn run_missing_search(
    mut project: Project,
    base: &Path,
    root: &Path,
    tools: &Toolchain,
    cancel: &CancelToken,
    obsolete: impl Fn() -> bool,
) -> Outcome<MissingSearched> {
    let check = || {
        if cancel.is_cancelled() || obsolete() {
            Err("media search cancelled or obsolete".to_string())
        } else {
            Ok(())
        }
    };
    let canonical_root = guarded(&check, || search::validate_root(base, root))?;
    guarded(&check, || {
        timeline::validate(&project).map_err(|e| e.to_string())
    })?;
    let initial_missing = guarded(&check, || {
        document_io::diagnose(&project, base).map_err(|e| e.to_string())
    })?;
    let eligible = unavailable_ids(&project, &initial_missing);
    if eligible.len() > 64 {
        check()?;
        return Err("media search exceeds 64 unavailable AssetIds".into());
    }
    let original = project.clone();
    let scan = guarded(&check, || {
        search::scan(base, root, || cancel.is_cancelled() || obsolete())
    })?;
    let mut report = MissingSearchReport {
        skipped_links: scan.skipped_links,
        ..Default::default()
    };
    let index = guarded(&check, || name_index(scan.files))?;
    let mut probed: HashMap<PathBuf, (Observation, Asset)> = HashMap::new();
    for id in &eligible {
        check()?;
        let asset = &original.assets[id];
        let candidates = index
            .get(basename(&asset.path)?)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let candidate = match candidates {
            [] => {
                report.not_found += 1;
                continue;
            }
            [candidate] => candidate,
            _ => {
                report.ambiguous += 1;
                continue;
            }
        };
        if !probed.contains_key(candidate) {
            let before = guarded(&check, || search::observe(base, candidate))?;
            let probe_path = guarded(&check, || checked_probe_path(&before.canonical))?;
            let replacement = guarded(&check, || {
                media::probe_asset(&probe_path, tools, cancel).map_err(|e| e.to_string())
            })?;
            let after = guarded(&check, || search::observe(base, candidate))?;
            if after != before {
                check()?;
                return Err("media search candidate changed while probing".into());
            }
            probed.insert(candidate.clone(), (before, replacement));
        }
        let (observation, replacement) = &probed[candidate];
        if compatible(asset, replacement) && asset.path != observation.relative {
            project.assets.get_mut(id).unwrap().path = observation.relative.clone();
            report.matched += 1;
        } else {
            report.incompatible += 1;
        }
        check()?;
    }
    guarded(&check, || {
        timeline::validate(&project).map_err(|e| e.to_string())
    })?;
    let missing = guarded(&check, || {
        document_io::diagnose(&project, base).map_err(|e| e.to_string())
    })?
    .into_iter()
    .map(|m| m.resolved_path)
    .collect();
    if guarded(&check, || search::validate_root(base, root))? != canonical_root {
        check()?;
        return Err("media search root changed".into());
    }
    // Deterministic final checks cover every probed unique candidate, including
    // those whose metadata was incompatible and never changed a Project path.
    let mut candidates: Vec<_> = probed.keys().collect();
    candidates.sort();
    for candidate in candidates {
        let now = guarded(&check, || search::observe(base, candidate))?;
        if now != probed[candidate].0 {
            check()?;
            return Err("media search candidate changed after probing".into());
        }
    }
    let final_original_missing = guarded(&check, || {
        document_io::diagnose(&original, base).map_err(|e| e.to_string())
    })?;
    let still_missing = unavailable_ids(&original, &final_original_missing);
    if !eligible.is_subset(&still_missing) {
        check()?;
        return Err("original missing media became available during search".into());
    }
    check()?;
    Ok(MissingSearched {
        project,
        missing,
        eligible,
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basename_uses_both_separators_and_preserves_case() {
        assert_eq!(
            basename(Path::new(r"old\nested/Clip.MP4")).unwrap(),
            "Clip.MP4"
        );
        assert_eq!(
            basename(Path::new(r"old/nested\clip.mp4")).unwrap(),
            "clip.mp4"
        );
    }

    #[test]
    fn index_keeps_duplicate_names_ambiguous_and_case_distinct() {
        let index = name_index(vec![
            "b/clip.mp4".into(),
            "a/clip.mp4".into(),
            "a/Clip.mp4".into(),
        ])
        .unwrap();
        assert_eq!(index["clip.mp4"].len(), 2);
        assert_eq!(index["Clip.mp4"], vec![PathBuf::from("a/Clip.mp4")]);
        assert!(!index.contains_key("absent.mp4"));
    }

    #[test]
    fn cancellation_observed_after_error_wins() {
        let calls = std::cell::Cell::new(0);
        let check = || {
            calls.set(calls.get() + 1);
            if calls.get() > 1 {
                Err("cancelled".into())
            } else {
                Ok(())
            }
        };
        let result: Outcome<()> = guarded(&check, || Err("I/O failure".into()));
        assert_eq!(result.unwrap_err(), "cancelled");
    }
}
