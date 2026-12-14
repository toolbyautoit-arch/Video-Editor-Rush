use super::*;
use std::collections::BTreeSet;

mod worker;
pub(super) use worker::run_missing_search;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MissingSearchReport {
    pub matched: usize,
    pub ambiguous: usize,
    pub not_found: usize,
    pub incompatible: usize,
    pub skipped_links: usize,
}

pub(super) struct PendingSearch {
    pub generation: u64,
    pub revision: u64,
    pub ticket: u64,
    pub project: Project,
    pub base: PathBuf,
    pub cancel: CancelToken,
}

impl Studio {
    pub fn relink_missing(&mut self, root: PathBuf) {
        let reason = if self.saving {
            Some("a project save is pending")
        } else if self.exporting {
            Some("an export is running")
        } else if self.relinking() {
            Some("another reconnect is pending")
        } else if self.tools.is_none() {
            Some("FFmpeg/ffprobe tools unavailable")
        } else {
            None
        };
        if let Some(reason) = reason {
            self.status = format!("Cannot search missing media: {reason}");
            return;
        }
        let tools = self.tools.clone().unwrap();
        let generation = self.generation.load(Ordering::Acquire);
        let revision = self.revision;
        let project = self.project.clone();
        let base = self.base_dir.clone();
        let ticket = self.ticket();
        let cancel = CancelToken::default();
        if self.enqueue(
            ticket,
            Work::MissingSearch {
                root,
                project: project.clone(),
                base: base.clone(),
                tools,
                cancel: cancel.clone(),
            },
        ) {
            self.pending_search = Some(PendingSearch {
                generation,
                revision,
                ticket,
                project,
                base,
                cancel,
            });
            self.last_missing_search_report = None;
            self.status = "Searching project folder for missing media...".into();
        } else {
            self.status =
                "Cannot search missing media: background queue is full or unavailable".into();
        }
    }

    pub fn missing_searching(&self) -> bool {
        self.pending_search.is_some()
    }

    pub fn cancel_missing_search(&mut self) {
        if let Some(pending) = self.pending_search.take() {
            pending.cancel.cancel();
            self.status = "Media search cancelled".into();
        }
        self.last_missing_search_report = None;
    }

    pub fn missing_search_report(&self) -> Option<&MissingSearchReport> {
        self.last_missing_search_report.as_ref()
    }

    pub(super) fn cancel_search_quietly(&mut self) {
        if let Some(pending) = self.pending_search.take() {
            pending.cancel.cancel();
        }
        self.last_missing_search_report = None;
    }

    pub(super) fn accept_missing_search(
        &mut self,
        stamp: (u64, u64, u64),
        base: PathBuf,
        result: Outcome<MissingSearched>,
    ) {
        let (generation, revision, ticket) = stamp;
        // Only the exact outstanding stamp owns its pending state. Stale replies
        // cannot clear a newer operation's status, token, or completed report.
        let Some(current_pending) = self.pending_search.as_ref() else {
            return;
        };
        if current_pending.generation != generation
            || current_pending.revision != revision
            || current_pending.ticket != ticket
            || generation != self.generation.load(Ordering::Acquire)
            || revision != self.revision
        {
            return;
        }
        let pending = self.pending_search.take().unwrap();
        if pending.cancel.is_cancelled()
            || pending.base != base
            || self.base_dir != base
            || self.project != pending.project
            || self.saving
            || self.exporting
        {
            pending.cancel.cancel();
            self.status = "Media search is obsolete; document or source changed.".into();
            return;
        }
        match result {
            Err(error) => {
                self.status = format!("Cannot search missing media: {error}");
            }
            Ok(searched) => {
                let invalid = || "Cannot search missing media: invalid path-only worker result";
                if searched.eligible.len() > 64
                    || searched
                        .eligible
                        .iter()
                        .any(|id| !pending.project.assets.contains_key(id))
                    || searched
                        .report
                        .matched
                        .checked_add(searched.report.ambiguous)
                        .and_then(|count| count.checked_add(searched.report.not_found))
                        .and_then(|count| count.checked_add(searched.report.incompatible))
                        != Some(searched.eligible.len())
                {
                    self.status = invalid().into();
                    return;
                }

                // Independently derive path changes from the pinned full project,
                // and reject any worker mutation outside Asset.path.
                if searched.project.assets.len() != pending.project.assets.len() {
                    self.status = invalid().into();
                    return;
                }
                let mut expected = pending.project.clone();
                let mut changed_ids = BTreeSet::new();
                for (id, original) in &pending.project.assets {
                    let Some(replacement) = searched.project.assets.get(id) else {
                        self.status = invalid().into();
                        return;
                    };
                    let mut only_path = replacement.clone();
                    only_path.path = original.path.clone();
                    if only_path != *original {
                        self.status = invalid().into();
                        return;
                    }
                    if replacement.path != original.path {
                        changed_ids.insert(id.clone());
                        expected.assets.get_mut(id).unwrap().path = replacement.path.clone();
                    }
                }
                if searched.project != expected
                    || changed_ids.len() != searched.report.matched
                    || changed_ids.len() > 64
                    || changed_ids.iter().any(|id| !searched.eligible.contains(id))
                    || timeline::validate(&searched.project).is_err()
                {
                    self.status = invalid().into();
                    return;
                }

                if changed_ids.is_empty() {
                    self.last_missing_search_report = Some(searched.report);
                    self.status = "Missing media search completed; no sources reconnected".into();
                    return;
                }
                let old = self.snapshot();
                Self::push_history(&mut self.undo, old);
                self.redo.clear();
                self.project = searched.project;
                self.missing = searched.missing;
                self.invalidate_preview(true);
                self.changed();
                // `changed` invalidates old transient observations; only publish
                // this accepted report after the single history transaction.
                self.last_missing_search_report = Some(searched.report);
                self.status = "Missing media reconnected".into();
            }
        }
    }
}
