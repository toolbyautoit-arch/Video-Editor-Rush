use crate::{document_io, project_io, timeline::Project};
use std::path::Path;

fn directory(path: &Path) -> &Path {
    if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    }
}

fn require_extension(path: &Path, extension: &str) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
    {
        return Err(format!("Expected a .{extension} file: {}", path.display()));
    }

    Ok(())
}

fn require_media(missing: &[document_io::MissingMedia]) -> Result<(), String> {
    if let Some(media) = missing.first() {
        return Err(format!(
            "Cannot export MLT: missing media: {}",
            media.stored_path.display()
        ));
    }

    Ok(())
}

/// Export a saved JSON document without replacing an existing file.
pub fn export_file(input: &Path, output: &Path) -> Result<(), String> {
    require_extension(input, "json")?;
    let (project, missing) = document_io::load(input).map_err(|e| e.to_string())?;
    require_media(&missing)?;
    export_project(&project, input.parent().unwrap_or(Path::new(".")), output)
}

/// Keep the MLT file beside the project so its relative media paths still resolve.
pub fn export_project(project: &Project, base: &Path, output: &Path) -> Result<(), String> {
    require_extension(output, "mlt")?;
    let base = directory(base);
    let parent = directory(output.parent().unwrap_or(Path::new(".")));
    let canonical = |path: &Path| {
        path.canonicalize()
            .map_err(|e| format!("Cannot resolve {}: {e}", path.display()))
    };
    if canonical(parent)? != canonical(base)? {
        return Err("MLT output must be in the same directory as the project".into());
    }

    let missing = document_io::diagnose(project, base).map_err(|e| e.to_string())?;
    require_media(&missing)?;
    let xml = super::export_xml(project)?;
    project_io::write_bytes_new(output, xml.as_bytes()).map_err(|e| e.to_string())
}
