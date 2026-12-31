use super::*;
use std::time::{Duration, Instant};

mod proxy;
mod scrub;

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
    pub project: Arc<Project>,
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
    // Set and consumed under the same lock as `pending`. Standalone Studio
    // clients and direct scrub jobs always default to full-resolution output.
    pub monitor_proxy: bool,
    pause_fill: bool,
    shutdown: Option<(thread::Thread, Receiver<()>)>,
}

impl PreviewSlot {
    // Let an already requested still finish. Cancel only speculative decoding
    // behind it and keep completed pictures available for the next seek.
    pub(super) fn pause_fill(&mut self) {
        self.pause_fill = true;
        if let Some((worker, _)) = &self.shutdown {
            worker.unpark();
        }
    }

    pub(super) fn enqueue(&mut self, job: PreviewJob, monitor_proxy: bool) {
        self.pending = Some(job);
        self.monitor_proxy = monitor_proxy;
        // Cached workers park without holding the mailbox alive. The normal
        // Condvar notification handles the uncached worker instead.
        if let Some((worker, _)) = &self.shutdown {
            worker.unpark();
        }
    }
}

impl Drop for PreviewSlot {
    fn drop(&mut self) {
        if let Some(cancel) = &self.active {
            cancel.cancel();
        }
        if let Some((worker, done)) = &self.shutdown
            && worker.id() != thread::current().id()
        {
            // Only final owner teardown waits, never seek/poll/replacement. Don't
            // let slow storage block application shutdown indefinitely.
            worker.unpark();
            let _ = done.recv_timeout(std::time::Duration::from_secs(1));
        }
    }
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
    let mailbox = Arc::downgrade(&slot);
    let (finished, done) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name("studio-scrub".into())
        .spawn(move || {
            const PROXY_IDLE: Duration = Duration::from_secs(30);
            let mut monitor: Option<(proxy::Proxy, scrub::CutCache, Instant)> = None;
            let mut scrub = scrub::Scrub::default();
            loop {
                // Release both caches outside the UI lock. The monitor can outlive
                // the short-lived exact decoder, including while it is building.
                if monitor
                    .as_ref()
                    .is_some_and(|(_, _, last)| last.elapsed() >= PROXY_IDLE)
                {
                    monitor = None;
                }
                let timeout = if scrub.idle() {
                    Some(Duration::from_millis(3))
                } else {
                    monitor
                        .as_ref()
                        .map(|(_, _, last)| PROXY_IDLE.saturating_sub(last.elapsed()))
                };
                let (job, use_proxy) = {
                    let Some(worker) = mailbox.upgrade() else {
                        break;
                    };
                    let mut state = worker.0.lock().unwrap();
                    if state.stop {
                        break;
                    }
                    if state.pending.is_none() && std::mem::take(&mut state.pause_fill) {
                        // Decoder teardown may wait for a reader thread. Never
                        // hold the UI mailbox while doing that work.
                        drop(state);
                        drop(worker);
                        if let Some((proxy, _, _)) = &mut monitor {
                            proxy.pause_fill();
                        }
                        scrub.pause_fill();
                        continue;
                    }
                    let Some(job) = state.pending.take() else {
                        if let Some(timeout) = timeout {
                            // Final owner drop can wait for cleanup while we park.
                            drop(state);
                            drop(worker);
                            thread::park_timeout(timeout);
                        } else {
                            drop(worker.1.wait(state).unwrap());
                        }
                        continue;
                    };
                    state.active = Some(job.cancel.clone());
                    (job, state.monitor_proxy)
                };
                // Give the requested monitor frame priority on this worker.
                // A failed or slow proxy can still use the exact renderer.
                let result = if use_proxy && !job.cancel.is_cancelled() {
                    let now = Instant::now();
                    let (proxy, cuts, last) = monitor.get_or_insert_with(|| {
                        (proxy::Proxy::default(), scrub::CutCache::default(), now)
                    });
                    *last = now;
                    proxy
                        .preview_wait(&job)
                        .map_or_else(|| scrub.monitor(&job, Some(cuts)), Ok)
                } else {
                    scrub.preview(&job)
                };
                let Some(worker) = mailbox.upgrade() else {
                    break;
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
            drop(monitor);
            drop(scrub);
            let _ = finished.send(());
        })
        .expect("start Studio scrub worker");
    slot.0.lock().unwrap().shutdown = Some((handle.thread().clone(), done));
    slot
}
