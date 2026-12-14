use super::*;

pub(super) struct PendingRelink {
    pub generation: u64,
    pub revision: u64,
    pub ticket: u64,
    pub asset: AssetId,
    pub original: Asset,
    pub base: PathBuf,
    pub cancel: CancelToken,
}

impl Studio {
    pub fn relinking(&self) -> bool {
        self.pending_relink.is_some() || self.missing_searching()
    }

    pub fn relink(&mut self, asset: AssetId, candidate: PathBuf) {
        let reason = if self.saving {
            Some("a project save is pending")
        } else if self.exporting {
            Some("an export is running")
        } else if self.relinking() {
            Some("another reconnect is pending")
        } else if self.tools.is_none() {
            Some("FFmpeg/ffprobe tools unavailable")
        } else if !self.project.assets.contains_key(&asset) {
            Some("unknown source AssetId")
        } else {
            None
        };
        if let Some(reason) = reason {
            self.status = format!("Cannot reconnect source: {reason}");
            return;
        }
        let original = self.project.assets[&asset].clone();
        let ticket = self.ticket();
        let cancel = CancelToken::default();
        let pending = PendingRelink {
            generation: self.generation.load(Ordering::Acquire),
            revision: self.revision,
            ticket,
            asset: asset.clone(),
            original: original.clone(),
            base: self.base_dir.clone(),
            cancel: cancel.clone(),
        };
        if self.enqueue(
            ticket,
            Work::Relink {
                asset,
                original,
                candidate,
                project: self.project.clone(),
                base: self.base_dir.clone(),
                tools: self.tools.clone().unwrap(),
                cancel,
            },
        ) {
            self.pending_relink = Some(pending);
            self.status = "Probing replacement source...".into();
        } else {
            self.status = "Cannot reconnect source: background queue is full or unavailable".into();
        }
    }

    pub(super) fn cancel_relink(&mut self) {
        if let Some(pending) = self.pending_relink.take() {
            pending.cancel.cancel();
        }
        // Document replacement/edit lifecycle quietly cancels both kinds of
        // reconnect and invalidates any transient search report.
        self.cancel_search_quietly();
    }

    pub(super) fn accept_relink(
        &mut self,
        stamp: (u64, u64, u64),
        asset: AssetId,
        original: Asset,
        base: PathBuf,
        result: Outcome<Relinked>,
    ) {
        let (generation, revision, ticket) = stamp;
        // An acknowledgement owns only its original ticket, never a newer one.
        if !self
            .pending_relink
            .as_ref()
            .is_some_and(|p| p.ticket == ticket && p.generation == generation)
        {
            return;
        }
        let pending = self.pending_relink.take().unwrap();
        if generation != self.generation.load(Ordering::Acquire)
            || revision != self.revision
            || revision != pending.revision
            || pending.asset != asset
            || pending.original != original
            || pending.base != base
            || self.base_dir != base
            || self.project.assets.get(&asset) != Some(&original)
            || pending.cancel.is_cancelled()
            || self.saving
            || self.exporting
        {
            pending.cancel.cancel();
            self.status = "Reconnect is obsolete; document or source changed.".into();
            return;
        }
        match result {
            Err(reason) => self.status = format!("Cannot reconnect source: {reason}"),
            Ok(relinked) => {
                let mut expected = self.project.clone();
                let Some(replacement) = relinked.project.assets.get(&asset) else {
                    self.status = "Cannot reconnect source: invalid path-only worker result".into();
                    return;
                };
                expected.assets.get_mut(&asset).unwrap().path = replacement.path.clone();
                if expected != relinked.project || timeline::validate(&relinked.project).is_err() {
                    self.status = "Cannot reconnect source: invalid path-only worker result".into();
                    return;
                }
                if relinked.project != self.project {
                    let old = self.snapshot();
                    Self::push_history(&mut self.undo, old);
                    self.redo.clear();
                    self.project = relinked.project;
                    self.missing = relinked.missing;
                    self.invalidate_preview(true);
                    self.changed();
                }
                self.status = "Source reconnected".into();
            }
        }
    }
}

pub(super) fn compatible(original: &Asset, replacement: &Asset) -> bool {
    let mut normalized = replacement.clone();
    normalized.path = original.path.clone();
    &normalized == original
}

/// Canonical Windows verbatim names can change identity when the prefix is
/// removed. Relink refuses those names rather than probing a normalized sibling.
/// This boundary is deliberately separate from ordinary import semantics.
pub(super) fn checked_probe_path(path: &Path) -> Outcome<PathBuf> {
    #[cfg(windows)]
    {
        let invalid = || "replacement path cannot be safely represented for probing".to_string();
        let text = path.to_str().ok_or_else(invalid)?;
        let local = text.strip_prefix(r"\\?\").unwrap_or(text);
        let bytes = local.as_bytes();
        if bytes.len() < 4
            || !bytes[0].is_ascii_alphabetic()
            || bytes[1] != b':'
            || bytes[2] != b'\\'
        {
            return Err(invalid());
        }
        for component in local[3..].split('\\') {
            if component.is_empty()
                || component.ends_with(['.', ' '])
                || component.chars().any(|c| {
                    c.is_control() || matches!(c, '/' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
                })
            {
                return Err(invalid());
            }
            let stem = component
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end_matches(' ')
                .to_ascii_uppercase();
            let numbered_device = stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|n| {
                    matches!(
                        n,
                        "1" | "2"
                            | "3"
                            | "4"
                            | "5"
                            | "6"
                            | "7"
                            | "8"
                            | "9"
                            | "\u{b9}"
                            | "\u{b2}"
                            | "\u{b3}"
                    )
                });
            if numbered_device
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
            {
                return Err(invalid());
            }
        }
        Ok(PathBuf::from(local))
    }
    #[cfg(not(windows))]
    {
        Ok(path.to_path_buf())
    }
}
#[derive(Eq, PartialEq)]
struct SourceObservation {
    relative: PathBuf,
    canonical: PathBuf,
    length: u64,
    modified: std::time::SystemTime,
}
fn observe(base: &Path, candidate: &Path) -> Outcome<SourceObservation> {
    let relative = document_io::replacement_path(base, candidate).map_err(|e| e.to_string())?;
    let canonical = base
        .join(&relative)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let metadata = std::fs::metadata(&canonical).map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("replacement must be a regular file".into());
    }
    Ok(SourceObservation {
        relative,
        canonical,
        length: metadata.len(),
        modified: metadata.modified().map_err(|e| e.to_string())?,
    })
}

pub(super) fn run_relink(
    source: (&AssetId, &Asset, &Path),
    mut project: Project,
    base: &Path,
    tools: &Toolchain,
    cancel: &CancelToken,
    obsolete: impl Fn() -> bool,
) -> Outcome<Relinked> {
    let (asset, original, candidate) = source;
    let check = || {
        if cancel.is_cancelled() || obsolete() {
            Err("reconnect cancelled or obsolete".to_string())
        } else {
            Ok(())
        }
    };
    check()?;
    let before = observe(base, candidate)?;
    check()?;
    let probed = media::probe_asset(&checked_probe_path(&before.canonical)?, tools, cancel)
        .map_err(|e| e.to_string())?;
    if !compatible(original, &probed) {
        return Err("Replacement metadata is incompatible; clip timing and source ranges must stay unchanged.".into());
    }
    check()?;
    if observe(base, candidate)? != before {
        return Err("replacement source changed while probing".into());
    }
    // An unavailable old source is valid. Only a safely resolved existing source
    // can establish a same-source no-op; retain its exact stored spelling.
    let same = document_io::replacement_path(base, &original.path)
        .ok()
        .and_then(|p| base.join(p).canonicalize().ok())
        .is_some_and(|p| p == before.canonical);
    if !same {
        project
            .assets
            .get_mut(asset)
            .ok_or("unknown source AssetId")?
            .path = before.relative;
    }
    timeline::validate(&project).map_err(|e| e.to_string())?;
    let missing = document_io::diagnose(&project, base)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|m| m.resolved_path)
        .collect();
    check()?;
    Ok(Relinked { project, missing })
}
