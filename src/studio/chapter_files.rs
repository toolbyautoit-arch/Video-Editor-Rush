//! Chapter serialization and publication run on the serial I/O worker.
use super::*;

pub(super) fn write(
    path: &Path,
    base: &Path,
    project: &Project,
    document: Option<&Path>,
    obsolete: impl Fn() -> bool,
) -> Outcome<PathBuf> {
    // Fail encoding before allocating any private staging directory or file.
    let bytes = crate::chapter_io::encode(project).map_err(|error| error.to_string())?;
    subtitle_files::write_bytes(path, base, project, document, &bytes, obsolete)
}

pub(super) fn write_as(
    path: &Path,
    base: &Path,
    project: &Project,
    document: Option<&Path>,
    format: crate::chapter_io::ChapterFormat,
    obsolete: impl Fn() -> bool,
) -> Outcome<PathBuf> {
    // Resolve each codec error before the unchanged protected byte publisher.
    let bytes = match format {
        crate::chapter_io::ChapterFormat::Ffmetadata => {
            crate::chapter_io::encode(project).map_err(|error| error.to_string())
        }
        crate::chapter_io::ChapterFormat::YoutubeText => {
            crate::chapter_io::encode_youtube(project).map_err(|error| error.to_string())
        }
    }?;
    subtitle_files::write_bytes(path, base, project, document, &bytes, obsolete)
}
