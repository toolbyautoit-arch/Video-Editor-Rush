use super::{AnalysisError, AudioSource, SourceKey, Waveform, extract_waveform};
use crate::{
    media::{CancelToken, Toolchain},
    timeline::Asset,
};
use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread,
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WaveformTicket {
    pub epoch: u64,
    pub request: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Submit {
    Queued,
    Replaced,
    Busy,
    Closed,
}
pub struct WaveformReply {
    pub ticket: WaveformTicket,
    pub key: Option<SourceKey>,
    pub result: Result<Arc<Waveform>, AnalysisError>,
}
struct Request {
    ticket: WaveformTicket,
    asset: Asset,
    base: PathBuf,
    cancel: CancelToken,
}
#[derive(Default)]
struct State {
    epoch: Option<u64>,
    serial: u64,
    closed: bool,
    pending: Option<Request>,
    active: Option<(WaveformTicket, CancelToken)>,
    completed: Option<WaveformReply>,
}
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    ready: Condvar,
}
pub struct WaveformHandle {
    shared: Arc<Shared>,
}
impl WaveformHandle {
    pub fn start(tools: Toolchain) -> Result<Self, AnalysisError> {
        let shared = Arc::new(Shared::default());
        let worker = shared.clone();
        thread::Builder::new()
            .name("source-waveform".into())
            .spawn(move || {
                loop {
                    let (req, serial) = {
                        let mut s = worker.state.lock().unwrap_or_else(|e| e.into_inner());
                        while !s.closed && s.pending.is_none() {
                            s = worker.ready.wait(s).unwrap_or_else(|e| e.into_inner());
                        }
                        if s.closed {
                            return;
                        }
                        let req = s.pending.take().unwrap();
                        s.active = Some((req.ticket, req.cancel.clone()));
                        (req, s.serial)
                    };
                    let source = AudioSource::resolve(&req.asset, &req.base, &req.cancel);
                    let key = source.as_ref().ok().map(|s| s.key().clone());
                    let result = source
                        .and_then(|s| extract_waveform(&s, &tools, &req.cancel))
                        .map(Arc::new);
                    let mut s = worker.state.lock().unwrap_or_else(|e| e.into_inner());
                    s.active = None;
                    if !s.closed && s.serial == serial && s.epoch == Some(req.ticket.epoch) {
                        s.completed = Some(WaveformReply {
                            ticket: req.ticket,
                            key,
                            result,
                        });
                    }
                }
            })?;
        Ok(Self { shared })
    }
    pub fn request(&self, ticket: WaveformTicket, asset: Asset, base: PathBuf) -> Submit {
        let mut s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.closed || s.epoch.is_some_and(|e| e != ticket.epoch) {
            return Submit::Closed;
        }
        s.epoch = Some(ticket.epoch);
        let replaced = s.pending.is_some() || s.active.is_some() || s.completed.is_some();
        if let Some((_, c)) = &s.active {
            c.cancel();
        }
        s.serial = s.serial.wrapping_add(1);
        s.completed = None;
        s.pending = Some(Request {
            ticket,
            asset,
            base,
            cancel: CancelToken::default(),
        });
        self.shared.ready.notify_one();
        if replaced {
            Submit::Replaced
        } else {
            Submit::Queued
        }
    }
    pub fn poll(&self) -> Option<WaveformReply> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .completed
            .take()
    }
    pub fn cancel(&self, ticket: WaveformTicket) {
        let mut s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.pending.as_ref().is_some_and(|r| r.ticket == ticket) {
            s.pending = None;
            s.completed = Some(WaveformReply {
                ticket,
                key: None,
                result: Err(AnalysisError::Cancelled),
            });
        }
        if let Some((t, c)) = &s.active
            && *t == ticket
        {
            c.cancel();
        }
    }
    pub fn invalidate(&self, epoch: u64) {
        let mut s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, c)) = &s.active {
            c.cancel();
        }
        s.epoch = Some(epoch);
        s.serial = s.serial.wrapping_add(1);
        s.pending = None;
        s.completed = None;
    }
}
impl Drop for WaveformHandle {
    fn drop(&mut self) {
        let mut s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        s.closed = true;
        s.pending = None;
        s.completed = None;
        if let Some((_, c)) = &s.active {
            c.cancel();
        }
        self.shared.ready.notify_all();
    }
}
