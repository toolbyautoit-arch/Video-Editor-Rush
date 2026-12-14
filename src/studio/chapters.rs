use super::*;

pub(super) struct PendingChapters {
    pub ticket: u64,
    pub project: Project,
    pub base: PathBuf,
    pub document: Option<PathBuf>,
    pub stamp: (u64, u64),
    pub path: PathBuf,
    pub format: crate::chapter_io::ChapterFormat,
}

impl Studio {
    /// Operational admission only; chapter validation and I/O belong to the worker.
    pub fn can_export_chapters(&self) -> bool {
        !self.saving
            && !self.exporting
            && !self.relinking()
            && self.pending_chapters.is_none()
            && self.pending_imports.is_empty()
            && self.pending_subtitles.is_empty()
    }

    /// Logical pending state, not the lifetime of best-effort obsolete physical work.
    pub fn chapters_exporting(&self) -> bool {
        self.pending_chapters.is_some()
    }

    pub fn export_chapters(&mut self, path: PathBuf) {
        self.export_chapters_as(path, crate::chapter_io::ChapterFormat::Ffmetadata);
    }

    pub fn export_chapters_as(&mut self, path: PathBuf, format: crate::chapter_io::ChapterFormat) {
        if !self.can_export_chapters() {
            self.status = "Cannot export chapters while another operation is pending".into();
            return;
        }
        let pending = PendingChapters {
            ticket: self.ticket(),
            project: self.project.clone(),
            base: self.base_dir.clone(),
            document: self.document_path.clone(),
            stamp: self.gesture_stamp(),
            path,
            format,
        };
        let work = match pending.format {
            crate::chapter_io::ChapterFormat::Ffmetadata => Work::ExportChapters {
                path: pending.path.clone(),
                base: pending.base.clone(),
                project: pending.project.clone(),
                document: pending.document.clone(),
            },
            crate::chapter_io::ChapterFormat::YoutubeText => Work::ExportChaptersAs {
                path: pending.path.clone(),
                base: pending.base.clone(),
                project: pending.project.clone(),
                document: pending.document.clone(),
                format: pending.format,
            },
        };
        if self.enqueue(pending.ticket, work) {
            self.pending_chapters = Some(pending);
            self.status = "Exporting marker chapter sidecar".into();
        }
    }

    pub(super) fn accept_chapters(&mut self, envelope: (u64, u64, u64), result: Outcome<PathBuf>) {
        let (generation, revision, ticket) = envelope;
        // Match the entire accepted envelope BEFORE taking anything. Old A can
        // never consume newer B, including equal-looking project ABA requests.
        if !self.pending_chapters.as_ref().is_some_and(|pending| {
            pending.ticket == ticket && pending.stamp == (generation, revision)
        }) {
            return;
        }
        let pending = self.pending_chapters.take().unwrap();
        // An own terminal always releases logical state; stale provenance must
        // not update status, document/savepoint, history or video job accounting.
        if pending.stamp != self.gesture_stamp()
            || pending.project != self.project
            || pending.base != self.base_dir
            || pending.document != self.document_path
        {
            return;
        }
        self.status = match result {
            Ok(path) => format!("Exported marker chapters {}", path.display()),
            Err(error) => format!(
                "Error exporting marker chapters {}: {error}",
                pending.path.display()
            ),
        };
    }
}
