use super::*;

pub(super) enum Work {
    ExportChaptersAs {
        path: PathBuf,
        base: PathBuf,
        project: Project,
        document: Option<PathBuf>,
        format: crate::chapter_io::ChapterFormat,
    },
    ExportChapters {
        path: PathBuf,
        base: PathBuf,
        project: Project,
        document: Option<PathBuf>,
    },
    MissingSearch {
        root: PathBuf,
        project: Project,
        base: PathBuf,
        tools: Toolchain,
        cancel: CancelToken,
    },
    Relink {
        asset: AssetId,
        original: Asset,
        candidate: PathBuf,
        project: Project,
        base: PathBuf,
        tools: Toolchain,
        cancel: CancelToken,
    },
    ImportExternal {
        path: PathBuf,
        base: PathBuf,
        tools: Toolchain,
        key: PathBuf,
        cancel: CancelToken,
    },
    Import {
        path: PathBuf,
        base: PathBuf,
        tools: Option<Toolchain>,
        key: PathBuf,
        cancel: CancelToken,
    },
    ImportSubtitles {
        path: PathBuf,
        base: PathBuf,
        format: subtitle_io::SubtitleFormat,
        target: timeline::SubtitleTrack,
        rate: Rate,
        prefix: String,
    },
    ExportSubtitles {
        path: PathBuf,
        base: PathBuf,
        format: subtitle_io::SubtitleFormat,
        target: timeline::SubtitleTrack,
        project: Project,
        document: Option<PathBuf>,
    },
    ExportMlt {
        project: Project,
        base: PathBuf,
        path: PathBuf,
    },
    Open(PathBuf),
    Save {
        path: PathBuf,
        project: Project,
        base: PathBuf,
    },
    Export {
        path: PathBuf,
        project: Project,
        base: PathBuf,
        tools: Toolchain,
        settings: ExportSettings,
        cancel: CancelToken,
    },
    Playback {
        project: Project,
        base: PathBuf,
        tools: Toolchain,
        at: Frame,
        paused: Arc<AtomicBool>,
        request: u64,
        cancel: CancelToken,
    },
}
pub(super) struct Job {
    pub generation: u64,
    pub revision: u64,
    pub ticket: u64,
    pub work: Work,
}
pub(super) struct Opened {
    pub project: Project,
    pub base: PathBuf,
    pub path: PathBuf,
    pub missing: Vec<PathBuf>,
}
pub(super) struct MissingSearched {
    pub project: Project,
    pub missing: Vec<PathBuf>,
    pub eligible: std::collections::BTreeSet<AssetId>,
    pub report: MissingSearchReport,
}
pub(super) struct Relinked {
    pub project: Project,
    pub missing: Vec<PathBuf>,
}
pub(super) struct Saved {
    pub missing: Vec<PathBuf>,
    pub project: Project,
    pub base: PathBuf,
    pub path: PathBuf,
}
pub(super) enum Done {
    ExportChapters(Outcome<PathBuf>),
    MissingSearch {
        base: PathBuf,
        result: Outcome<MissingSearched>,
    },
    Relink {
        asset: AssetId,
        original: Asset,
        base: PathBuf,
        result: Outcome<Relinked>,
    },
    ImportExternal {
        key: PathBuf,
        result: Outcome<super::managed_import::Imported>,
    },
    Import {
        key: PathBuf,
        result: Outcome<Asset>,
    },
    ImportSubtitles {
        target: timeline::SubtitleTrack,
        result: Outcome<(Vec<timeline::SubtitleCue>, Vec<String>)>,
    },
    ExportSubtitles(Outcome<PathBuf>),
    ExportMlt(Outcome<PathBuf>),
    Open(Outcome<Opened>),
    Save(Outcome<Saved>),
    Export {
        cancel: CancelToken,
        result: Outcome<ExportHandle>,
    },
    Playback {
        request: u64,
        cancel: CancelToken,
        result: Outcome<PlaybackHandle>,
    },
}
pub(super) struct Reply {
    pub generation: u64,
    pub revision: u64,
    pub ticket: u64,
    pub done: Done,
}
pub(super) struct PreviewJob {
    pub generation: u64,
    pub revision: u64,
    pub request: u64,
    pub project: Project,
    pub base: PathBuf,
    pub tools: Toolchain,
    pub frame: Frame,
    pub cancel: CancelToken,
}
pub(super) struct PreviewReply {
    pub generation: u64,
    pub revision: u64,
    pub request: u64,
    pub result: Outcome<PreviewFrame>,
}
#[derive(Default)]
pub(super) struct PreviewSlot {
    pub pending: Option<PreviewJob>,
    pub active: Option<CancelToken>,
    pub completed: Option<PreviewReply>,
    pub stop: bool,
}

pub(super) fn import_key(path: &Path, base: &Path) -> PathBuf {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !clean.pop() {
                    clean.push(component.as_os_str());
                }
            }
            other => clean.push(other.as_os_str()),
        }
    }
    clean
}
// canonicalize() returns a verbatim disk prefix on Windows; the media boundary
// intentionally rejects UNC/device inputs. Strip only a known local disk prefix.
pub(super) fn probe_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(text) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\"))
        && text.as_bytes().get(1) == Some(&b':')
        && text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
    {
        return PathBuf::from(text);
    }
    path.to_path_buf()
}
fn absolute(path: &Path) -> Outcome<PathBuf> {
    path.canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))
}
fn parent(path: &Path) -> PathBuf {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf()
}
fn destination(path: &Path) -> Outcome<PathBuf> {
    Ok(absolute(&parent(path))?.join(path.file_name().ok_or("destination must name a file")?))
}
fn stale(
    generation: u64,
    revision: u64,
    epoch: &AtomicU64,
    clock: &AtomicU64,
    shutdown: &CancelToken,
) -> bool {
    shutdown.is_cancelled()
        || generation != epoch.load(Ordering::Acquire)
        || revision != clock.load(Ordering::Acquire)
}
// Keep publication injectable at this worker boundary: callers still supply the
// guarded no-replace publisher, while preparation and its result stay together.
pub(super) fn save_project(
    path: &Path,
    project: &Project,
    base: &Path,
    obsolete: impl Fn() -> bool,
    publish: impl FnOnce(&Path, &Project) -> Outcome<()>,
) -> Outcome<Saved> {
    if obsolete() {
        return Err("obsolete save request".into());
    }
    let path = destination(path)?;
    let new_base = parent(&path);
    let project = document_io::rebase(project, base, &new_base).map_err(|e| e.to_string())?;
    let missing = document_io::diagnose(&project, &new_base)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|m| m.resolved_path)
        .collect();
    let base = if absolute(base)? == new_base {
        base.to_path_buf()
    } else {
        new_base
    };
    // Diagnostic observations and base identity are captured before publication.
    // Successful no-replace publication must not become a later preparation error.
    if obsolete() {
        return Err("obsolete save request".into());
    }
    publish(&path, &project)?;
    Ok(Saved {
        missing,
        project,
        base,
        path,
    })
}
pub(super) fn start_io(
    epoch: Arc<AtomicU64>,
    clock: Arc<AtomicU64>,
    shutdown: CancelToken,
) -> (SyncSender<Job>, Receiver<Reply>, SyncSender<Reply>) {
    let (sender, work) = mpsc::sync_channel::<Job>(IO_CAPACITY);
    let (completed, replies) = mpsc::sync_channel(IO_CAPACITY);
    let reply_sender = completed.clone();
    let cleanup = super::managed_import::cleanup_worker();
    thread::Builder::new().name("studio-io".into()).spawn(move||{while let Ok(job)=work.recv(){
        if shutdown.is_cancelled()||job.generation!=epoch.load(Ordering::Acquire){continue;}
        let obsolete=||stale(job.generation,job.revision,&epoch,&clock,&shutdown);
        let done=match job.work {
            Work::ExportChapters {path,base,project,document} => Done::ExportChapters(super::chapter_files::write(&path,&base,&project,document.as_deref(),obsolete)),
            Work::ExportChaptersAs {path,base,project,document,format} => Done::ExportChapters(super::chapter_files::write_as(&path,&base,&project,document.as_deref(),format,obsolete)),
            Work::MissingSearch {root,project,base,tools,cancel} => {
                let result=super::missing_search::run_missing_search(project,&base,&root,&tools,&cancel,obsolete);
                Done::MissingSearch {base,result}
            },
            Work::Relink {asset,original,candidate,project,base,tools,cancel} => {
                let result=super::relink::run_relink((&asset,&original,&candidate),project,&base,&tools,&cancel,obsolete);
                Done::Relink {asset,original,base,result}
            },
            Work::ImportExternal {path,base,tools,key,cancel} => {
let obsolete_import = || shutdown.is_cancelled() || job.generation != epoch.load(Ordering::Acquire);
Done::ImportExternal {key,result:super::managed_import::run(&path,&base,&tools,&cancel,obsolete_import,&cleanup)}
},
Work::Import{path,base,tools,key,cancel}=>Done::Import{key,result:(||{if shutdown.is_cancelled()||cancel.is_cancelled(){return Err("import cancelled".into());}let base=absolute(&base)?;let path=absolute(&if path.is_absolute(){path}else{base.join(path)})?;if !path.is_file(){return Err("media must be a regular file".into());}let relative=path.strip_prefix(&base).map_err(|_|"media is outside the project base; copying and parent traversal are not supported")?.to_path_buf();if relative.as_os_str().is_empty(){return Err("media must name a file inside the project base".into());}let tools=tools.ok_or("FFmpeg/ffprobe tools unavailable")?;let mut asset=media::probe_asset(&probe_path(&path),&tools,&cancel).map_err(|e|e.to_string())?;asset.path=relative;Ok(asset)})()},
            Work::ImportSubtitles {path,base,format,target,rate,prefix} => {
let result=(||{ if obsolete(){return Err("obsolete subtitle import".into());} let result=super::subtitle_files::read(&path,&base,format,rate,&prefix)?; if obsolete(){return Err("obsolete subtitle import".into());} Ok(result) })(); Done::ImportSubtitles {target,result}
},
Work::ExportSubtitles {path,base,format,target,project,document} => Done::ExportSubtitles((||{if obsolete(){return Err("obsolete subtitle export".into());} super::subtitle_files::write(&path,&base,&project,document.as_deref(),&target,format,obsolete)})()),
            Work::ExportMlt { project, base, path } => Done::ExportMlt(if obsolete() {
                Err("obsolete MLT export".into())
            } else {
                crate::mlt::export_project(&project, &base, &path).map(|()| path)
            }),
Work::Open(path)=>Done::Open((||{if obsolete(){return Err("obsolete open request".into());}let path=absolute(&path)?;let (project,missing)=document_io::load(&path).map_err(|e|e.to_string())?;Ok(Opened{project,base:parent(&path),path,missing:missing.into_iter().map(|m|m.resolved_path).collect()})})()),
            Work::Save{path,project,base}=>Done::Save(save_project(&path,&project,&base,obsolete,|path,project| document_io::save_new(path,project).map_err(|e|e.to_string()))),
            Work::Export{path,project,base,tools,settings,cancel}=>{let result=(||{if obsolete()||cancel.is_cancelled(){return Err("export cancelled or obsolete".into());}let plan=render::timeline::compile(&project,&base).map_err(|e|e.to_string())?;if obsolete()||cancel.is_cancelled(){return Err("export cancelled or obsolete".into());}let h=render::timeline::start_export_with_settings_and_cancel(plan,tools,path,settings,cancel.clone()).map_err(|e|e.to_string())?;if obsolete()||cancel.is_cancelled(){h.cancel.cancel();return Err("export cancelled or obsolete".into());}Ok(h)})();Done::Export{cancel,result}},
            Work::Playback{project,base,tools,at,paused,request,cancel}=>{let result=(||{if obsolete()||cancel.is_cancelled(){return Err("playback cancelled or obsolete".into());}let plan=render::timeline::compile(&project,&base).map_err(|e|e.to_string())?;if obsolete()||cancel.is_cancelled(){return Err("playback cancelled or obsolete".into());}let h=playback::start_with_pause(plan,tools,at,paused)?;if obsolete()||cancel.is_cancelled(){h.cancel();return Err("playback cancelled or obsolete".into());}Ok(h)})();Done::Playback{request,cancel,result}},
        };
        if completed.send(Reply{generation:job.generation,revision:job.revision,ticket:job.ticket,done}).is_err(){break;}
    }}).expect("start Studio I/O worker");
    (sender, replies, reply_sender)
}
pub(super) fn start_preview() -> Arc<(Mutex<PreviewSlot>, Condvar)> {
    let slot = Arc::new((Mutex::new(PreviewSlot::default()), Condvar::new()));
    let worker = slot.clone();
    thread::Builder::new()
        .name("studio-scrub".into())
        .spawn(move || {
            loop {
                let job = {
                    let mut state = worker.0.lock().unwrap();
                    while state.pending.is_none() && !state.stop {
                        state = worker.1.wait(state).unwrap();
                    }
                    if state.stop {
                        break;
                    }
                    let job = state.pending.take().unwrap();
                    state.active = Some(job.cancel.clone());
                    job
                };
                let result = if job.cancel.is_cancelled() {
                    Err("preview cancelled".into())
                } else {
                    render::timeline::compile(&job.project, &job.base)
                        .and_then(|p| {
                            render::timeline::preview(&p, &job.tools, job.frame, &job.cancel)
                        })
                        .map_err(|e| e.to_string())
                };
                let mut state = worker.0.lock().unwrap();
                if !state.stop && !job.cancel.is_cancelled() {
                    state.completed = Some(PreviewReply {
                        generation: job.generation,
                        revision: job.revision,
                        request: job.request,
                        result,
                    });
                }
                state.active = None;
            }
        })
        .expect("start Studio scrub worker");
    slot
}
