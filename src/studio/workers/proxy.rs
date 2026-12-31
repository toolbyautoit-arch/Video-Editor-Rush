//! Source-grid proxies for interactive monitor requests only. A miss can briefly
//! wait on the scrub worker before falling back to the full renderer.
use super::{PreviewFrame, PreviewJob};
use crate::{
    media::CancelToken,
    timeline::{self, Effects, Profile, Project, TrackKind, VideoInfo},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::{Arc, Condvar, Mutex, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

const MAX_BYTES: usize = 192 * 1024 * 1024;
const MAX_SOURCES: usize = 4;
// Bound both the decode work for tiny images and the overhead of frame entries.
const MAX_FRAMES: i64 = 960;
const MAX_NATIVE_FRAMES: i64 = 4096;

#[derive(PartialEq)]
struct File {
    path: PathBuf,
    modified: SystemTime,
    len: u64,
}

impl File {
    fn new(path: PathBuf) -> Option<Self> {
        let meta = path.metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        Some(Self {
            path,
            modified: meta.modified().ok()?,
            len: meta.len(),
        })
    }

    fn tool(path: &Path, name: &str) -> Option<Self> {
        if !path.is_absolute()
            || !path.file_stem()?.eq_ignore_ascii_case(name)
            || path
                .extension()
                .is_some_and(|ext| !ext.eq_ignore_ascii_case("exe"))
        {
            return None;
        }
        Self::new(path.to_owned())
    }
}

#[derive(PartialEq)]
struct Source {
    media: File,
    ffmpeg: File,
    ffprobe: File,
    profile: Profile,
    video: VideoInfo,
    frames: i64,
    native_frames: i64,
}

impl Source {
    fn at(job: &PreviewJob, composited: bool) -> Option<(Self, i64, i64)> {
        let p = &job.project;
        if !p.transitions.is_empty()
            || p.subtitle_tracks
                .iter()
                .any(|t| !t.hidden && !t.cues.is_empty())
        {
            return None;
        }
        let mut selected = None;
        for track in p
            .tracks
            .iter()
            .filter(|t| !t.hidden && t.kind == TrackKind::Video)
        {
            for clip in &track.clips {
                // Other cuts do not contribute pixels at this position. Keep the
                // source cache usable when an unrelated clip has visual effects.
                if job.frame < clip.start || job.frame >= clip.end().ok()? {
                    continue;
                }
                let asset = p.assets.get(&clip.asset_id)?;
                let Some(video) = &asset.video else { continue };
                // A split preserves the original effects clock. Its offset and audio
                // routing don't influence a neutral picture, even on a trimmed cut.
                let fx = &clip.effects;
                let neutral = Effects {
                    offset: fx.offset,
                    audio_muted: fx.audio_muted,
                    volume: fx.volume.clone(),
                    enabled: fx.enabled,
                    ..Effects::neutral(fx.length)
                };
                if asset.still_image
                    || (!composited && fx.enabled && *fx != neutral)
                    || asset.duration_rate != video.frame_rate
                    || video.start_pts != 0
                    || asset.audio.as_ref().is_some_and(|a| a.start_pts != 0)
                {
                    return None;
                }
                // Keep cached frames indexed by source, independent of a clip's
                // current speed. Overlapping layers still need the compositor.
                if selected.is_some() {
                    return None;
                }
                let at = clip.integer_source_frame(job.frame.0 - clip.start.0)?;
                selected = Some((asset, video, at, i64::from(clip.speed.num)));
            }
        }
        let (asset, video, at, step) = selected?;
        let tb = video.time_base;
        let rate = video.frame_rate;
        let native = u64::from(rate.num) * u64::from(p.profile.frame_rate.den);
        let project = u64::from(rate.den) * u64::from(p.profile.frame_rate.num);
        // Integer CFR decimation shares the renderer's absolute fps-filter grid.
        // Other conversions keep using the compositor until their seek phase is
        // independently verified. A common example here is 60 fps in a 30 fps project.
        if native < project
            || !native.is_multiple_of(project)
            || native / project > MAX_NATIVE_FRAMES as u64
            || asset.duration.0 > 1_000_000_000
            || !(u64::from(tb.den) * u64::from(rate.den))
                .is_multiple_of(u64::from(tb.num) * u64::from(rate.num))
        {
            return None;
        }
        let ffmpeg = File::tool(&job.tools.ffmpeg, "ffmpeg")?;
        let ffprobe = File::tool(&job.tools.ffprobe, "ffprobe")?;
        // Match the renderer's portable project-relative path and containment rules.
        let root = job.base.canonicalize().ok()?;
        let relative: PathBuf = asset
            .path
            .to_str()?
            .split(['/', '\\'])
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        let path = root.join(relative).canonicalize().ok()?;
        if !path.starts_with(root) {
            return None;
        }
        let media = File::new(path)?;
        Some((
            Self {
                media,
                ffmpeg,
                ffprobe,
                profile: p.profile.clone(),
                video: video.clone(),
                frames: asset.duration_at(p.profile.frame_rate).ok()?.0,
                native_frames: asset.duration.0,
            },
            at,
            step,
        ))
    }

    fn size(&self) -> (u32, u32) {
        let (w, h) = (self.profile.width, self.profile.height);
        let even = |v: u32| (v & !1).max(2);
        if w <= 480 && h <= 270 {
            (w, h)
        } else if w * 270 >= h * 480 {
            (480, even(h * 480 / w))
        } else {
            (even(w * 270 / h), 270)
        }
    }

    fn stride(&self) -> usize {
        let (w, h) = self.size();
        (w * h * 3 / 2) as usize
    }

    fn decimation(&self) -> i64 {
        (u64::from(self.video.frame_rate.num) * u64::from(self.profile.frame_rate.den)
            / (u64::from(self.video.frame_rate.den) * u64::from(self.profile.frame_rate.num)))
            as i64
    }

    fn window(&self, at: i64) -> Range<i64> {
        let count = self
            .frames
            .min(MAX_FRAMES)
            .min(MAX_NATIVE_FRAMES / self.decimation())
            .min((MAX_BYTES / self.stride()) as i64);
        let start = (at - count / 2).clamp(0, self.frames - count);
        start..start + count
    }

    // Check the selected stream, not just the persisted project metadata. In
    // particular VideoInfo cannot tell us about alpha, display transforms or SAR.
    fn matches_probe(&self, probe: &Value, window: &Range<i64>) -> bool {
        let Some(s) = probe["streams"].as_array().and_then(|s| s.first()) else {
            return false;
        };
        let rate = self.video.frame_rate;
        let tb = self.video.time_base;
        let fps = format!("{}/{}", rate.num, rate.den);
        let ticks = u64::from(tb.den) * u64::from(rate.den);
        let divisor = u64::from(tb.num) * u64::from(rate.num);
        let duration = (ticks / divisor).checked_mul(self.native_frames as u64);
        let factor = self.decimation();
        let native_window = window.start * factor..(window.end * factor).min(self.native_frames);
        s["codec_type"] == "video"
            && s["index"] == self.video.stream_index
            && s["width"] == self.video.width
            && s["height"] == self.video.height
            && s["avg_frame_rate"] == fps
            && s["r_frame_rate"] == fps
            && s["time_base"] == format!("{}/{}", tb.num, tb.den)
            && ticks.is_multiple_of(divisor)
            && duration.is_some()
            && s["duration_ts"].as_u64() == duration
            && s["nb_frames"].as_str().and_then(|n| n.parse::<i64>().ok())
                == Some(self.native_frames)
            && s["start_pts"] == 0
            && probe["format"]["start_time"] == "0.000000"
            && s["sample_aspect_ratio"].as_str().is_some_and(|sar| {
                sar.split_once(':').is_some_and(|(n, d)| {
                    matches!((n.parse::<u32>(), d.parse::<u32>()), (Ok(1..), Ok(1..)))
                })
            })
            && matches!(s["pix_fmt"].as_str(), Some("yuv420p" | "nv12"))
            && matches!(s["field_order"].as_str(), None | Some("progressive"))
            && s["disposition"]["attached_pic"] == 0
            && s["side_data_list"].is_null()
            && s["alpha_mode"].is_null()
            && s["tags"].as_object().is_none_or(|tags| {
                !tags.keys().any(|k| {
                    k.eq_ignore_ascii_case("rotate") || k.eq_ignore_ascii_case("alpha_mode")
                })
            })
            && exact_pts(&probe["packets"], ticks / divisor, &native_window)
    }

    fn seconds(&self, index: i64) -> i64 {
        let rate = self.profile.frame_rate;
        index * i64::from(rate.den) / i64::from(rate.num)
    }

    fn probe(&self, cancel: &CancelToken, window: &Range<i64>) -> bool {
        // Read only this window plus GOP/reorder slack. The packet scan needs no
        // pixel decode, and even an hour-long source doesn't require a full pass.
        let start = (self.seconds(window.start) - 1).max(0);
        let end = self.seconds(window.end) + 2;
        let mut cmd = Command::new(&self.ffprobe.path);
        cmd.args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
        ])
        .arg(self.video.stream_index.to_string())
        .arg("-read_intervals")
        .arg(format!("{start}%{end}"))
        .args([
            "-show_streams",
            "-show_entries",
            "format=start_time:packet=pts",
            "-of",
            "json=compact=1",
            "-i",
        ])
        .arg(&self.media.path);
        run(cmd, cancel, |pipe| {
            let mut bytes = Vec::new();
            pipe.take(256 * 1024).read_to_end(&mut bytes).is_ok()
                && serde_json::from_slice(&bytes).is_ok_and(|p| self.matches_probe(&p, window))
        })
    }

    fn decoder(&self, span: Range<i64>) -> Command {
        let mut cmd = Command::new(&self.ffmpeg.path);
        let (w, h) = self.size();
        let rate = self.profile.frame_rate;
        let (first, end) = (span.start, span.end);
        // Only the partial final output can need the preceding held picture.
        // Seeking before an exact keyframe elsewhere would reopen its entire GOP.
        let factor = self.decimation();
        let normal_end = (2 * self.native_frames + factor) / (2 * factor);
        let seek_frame = first.min(normal_end.saturating_sub(1).max(0));
        // Round up for demux keyframe selection, retaining preroll with noaccurate_seek.
        // The verified absolute-PTS filter below selects the exact project frame.
        let micros =
            (i128::from(seek_frame) * i128::from(rate.den) * 1_000_000 + i128::from(rate.num) - 1)
                / i128::from(rate.num);
        cmd.args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-copyts",
            "-filter_threads",
            "1",
            "-threads",
            "6",
            "-protocol_whitelist",
            "file",
        ]);
        if micros > 0 {
            cmd.arg("-ss")
                .arg(format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000));
            cmd.arg("-noaccurate_seek");
        }
        // Preserve the absolute zero-based clock across input seeks. On the fps
        // time base, PTS is the exact source-grid index. Never silently renumber
        // a late first frame (or a gap) as `first` on a raw, headerless pipe.
        let vf = format!(
            "fps={}/{},tpad=stop_mode=clone:stop=1,trim=start_pts={first}:end_pts={end},select='eq(pts,selected_n+{first})',scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1:flags=fast_bilinear:out_color_matrix=bt601:out_range=tv,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2",
            rate.num, rate.den
        );
        cmd.arg("-i")
            .arg(&self.media.path)
            .arg("-map")
            .arg(format!("0:{}", self.video.stream_index))
            .args([
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &vf,
                "-frames:v",
                &(end - first).to_string(),
                "-fps_mode",
                "passthrough",
                "-threads:v",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "rawvideo",
                "pipe:1",
            ]);
        cmd
    }
}

// Share only the timestamp proof with the full-resolution monitor renderer.
// This path still runs the project's filters, at the original canvas size.
pub(super) fn verified_scrub(job: &PreviewJob, input: &Path) -> bool {
    let fps = job.project.profile.frame_rate;
    if fps.den != 1 {
        return false;
    }
    let Some((source, at, step)) = Source::at(job, true) else {
        return false;
    };
    let start = at - at % i64::from(fps.num);
    let end = source.frames.min(at + 30 * step);
    if source.media.path != input || source.decimation() > 2 || start == 0 || end <= start {
        return false;
    }
    source.probe(&job.cancel, &(start..end))
}

// Matching average and nominal rates alone don't exclude VFR. Packet order is
// decode order, so check a set of PTS values, not a monotonically increasing list.
fn exact_pts(packets: &Value, step: u64, window: &Range<i64>) -> bool {
    let Some(packets) = packets.as_array() else {
        return false;
    };
    let mut seen = vec![false; (window.end - window.start) as usize];
    for packet in packets {
        let Some(pts) = packet["pts"].as_u64() else {
            return false;
        };
        if !pts.is_multiple_of(step) {
            return false;
        }
        let index = (pts / step) as i64;
        if window.contains(&index) {
            let present = &mut seen[(index - window.start) as usize];
            if *present {
                return false;
            }
            *present = true;
        }
    }
    seen.iter().all(|&present| present)
}
// A scoped pipe reader can block in read_exact. Its owner can always interrupt
// that read, even during ffprobe, by killing and reaping the direct child first.
fn run(
    mut cmd: Command,
    cancel: &CancelToken,
    read: impl FnOnce(ChildStdout) -> bool + Send,
) -> bool {
    if cancel.is_cancelled() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let pipe = child.stdout.take().expect("piped stdout");
    thread::scope(|scope| {
        let Ok(reader) = thread::Builder::new()
            .name("proxy-pipe".into())
            .spawn_scoped(scope, move || read(pipe))
        else {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        while !cancel.is_cancelled() && Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return reader.join().unwrap_or(false) && status.success();
                }
                Ok(None) => thread::sleep(Duration::from_millis(4)),
                Err(_) => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        false
    })
}

struct Bank {
    source: Arc<Source>,
    rejected: bool,
    verified: Option<Range<i64>>,
    frames: BTreeMap<i64, Arc<Vec<u8>>>,
}

#[derive(Clone)]
struct Build {
    source: Arc<Source>,
    window: Range<i64>,
    at: i64,
    cancel: CancelToken,
}

#[derive(Default)]
struct State {
    banks: VecDeque<Bank>,
    active: Option<Build>,
    next: i64,
    pending: bool,
    stop: bool,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

impl State {
    fn cancel(&mut self) {
        self.pending = false;
        if let Some(active) = self.active.take() {
            active.cancel.cancel();
        }
    }

    fn lookup(&mut self, source: Source, at: i64, interactive: bool) -> Option<Arc<Vec<u8>>> {
        if !self.banks.front().is_some_and(|b| *b.source == source) {
            self.cancel();
            let bank = if let Some(i) = self.banks.iter().position(|b| *b.source == source) {
                self.banks.remove(i).unwrap()
            } else {
                self.banks.truncate(MAX_SOURCES - 1);
                Bank {
                    source: Arc::new(source),
                    rejected: false,
                    verified: None,
                    frames: BTreeMap::new(),
                }
            };
            self.banks.push_front(bank);
        }
        let bank = &self.banks[0];
        let image = bank.frames.get(&at).cloned();
        if bank.rejected {
            return None;
        }
        // Hysteresis: keep generating across nearby requests, but start extending
        // before scrubbing runs into either edge of a long source window.
        if let Some(work) = &self.active {
            let w = &work.window;
            let margin = (w.end - w.start) / 8;
            // A reverse miss or a jump within the same window must not queue
            // behind hundreds of speculative frames from the previous seek.
            if (image.is_some() || !interactive || (self.next..=self.next + 12).contains(&at))
                && (w.start == 0 || at >= w.start + margin)
                && (w.end == work.source.frames || at < w.end - margin)
            {
                return image;
            }
        } else if image.is_some() {
            return image;
        }
        let source = bank.source.clone();
        self.cancel();
        self.next = at;
        self.active = Some(Build {
            window: source.window(at),
            source,
            at,
            cancel: CancelToken::default(),
        });
        self.pending = true;
        image
    }

    fn put(&mut self, work: &Build, index: i64, bytes: Vec<u8>) -> bool {
        // This same lock protects cancellation and promotion of the front bank.
        if work.cancel.is_cancelled() {
            return false;
        }
        self.next = index + 1;
        let frames = &mut self.banks[0].frames;
        if frames.insert(index, Arc::new(bytes)).is_some() {
            return true;
        }
        // Across cuts and multiple files the budget is shared, not per source.
        // Evict cold sources first, then the far edge of the previous window.
        while self
            .banks
            .iter()
            .map(|b| b.frames.len() * b.source.stride())
            .sum::<usize>()
            > MAX_BYTES
            || self.banks.iter().map(|b| b.frames.len()).sum::<usize>() > MAX_FRAMES as usize
        {
            let bank = self
                .banks
                .iter_mut()
                .rev()
                .find(|b| !b.frames.is_empty())
                .unwrap();
            if bank.frames.first_key_value().unwrap().0 < &work.window.start {
                bank.frames.pop_first();
            } else {
                bank.frames.pop_last();
            }
        }
        true
    }
}

fn generate(shared: &Shared, work: &Build) {
    let source = &work.source;
    // Get the requested area into RAM first, then backfill the reverse side.
    // Trim already warm edges so extending a sliding window doesn't rebuild it.
    let w = &work.window;
    let split = work.at;
    // Show the first frame without scanning the rest of the movie. On a later
    // jump, short sources can be verified once for all remaining windows.
    let verification = if work.at != 0 && source.native_frames <= MAX_NATIVE_FRAMES {
        0..source.frames
    } else {
        w.clone()
    };
    let mut verified = shared.0.lock().unwrap().banks[0]
        .verified
        .as_ref()
        .is_some_and(|r| r.start <= w.start && r.end >= w.end);
    for mut span in [split..w.end, w.start..split] {
        {
            let state = shared.0.lock().unwrap();
            if work.cancel.is_cancelled() {
                return;
            }
            let ready = &state.banks[0].frames;
            while !span.is_empty() && ready.contains_key(&span.start) {
                span.start += 1;
            }
            while !span.is_empty() && ready.contains_key(&(span.end - 1)) {
                span.end -= 1;
            }
        }
        if span.is_empty() {
            continue;
        }
        let cmd = source.decoder(span.clone());
        // Overlap process startup and decoding with the first timestamp check.
        // Pipe backpressure bounds speculation. Never publish unverified pixels.
        let done = thread::scope(|scope| {
            let proof = if verified {
                None
            } else {
                let Ok(probe) = thread::Builder::new()
                    .name("proxy-grid".into())
                    .spawn_scoped(scope, || source.probe(&work.cancel, &verification))
                else {
                    return false;
                };
                Some(probe)
            };
            run(cmd, &work.cancel, |mut pipe| {
                if let Some(probe) = proof {
                    let ok = probe.join().unwrap_or(false);
                    let mut state = shared.0.lock().unwrap();
                    if work.cancel.is_cancelled() {
                        return false;
                    }
                    if !ok {
                        state.banks[0].rejected = true;
                        shared.1.notify_all();
                        return false;
                    }
                    state.banks[0].verified = Some(verification.clone());
                }
                for i in span {
                    let mut data = vec![0; source.stride()];
                    if pipe.read_exact(&mut data).is_err()
                        || !shared.0.lock().unwrap().put(work, i, data)
                    {
                        return false;
                    }
                    shared.1.notify_all();
                }
                true
            })
        });
        if !done {
            return;
        }
        verified = true;
    }
}

fn worker(shared: Shared) {
    loop {
        let work = {
            let mut state = shared
                .1
                .wait_while(shared.0.lock().unwrap(), |s| !s.stop && !s.pending)
                .unwrap();
            if state.stop {
                return;
            }
            state.pending = false;
            state.active.clone().unwrap()
        };
        generate(&shared, &work);
        let mut state = shared.0.lock().unwrap();
        if !work.cancel.is_cancelled() {
            state.active = None;
            shared.1.notify_all();
        }
    }
}

// Only convert the requested frame. FFmpeg normalizes the cached 4:2:0 planes
// to limited-range BT.601. Two adjacent pixels share the same chroma terms.
fn rgba((width, height): (u32, u32), planes: &[u8]) -> PreviewFrame {
    let w = width as usize;
    let pixels = w * height as usize;
    let (y, uv) = planes.split_at(pixels);
    let (u, v) = uv.split_at(pixels / 4);
    let mut rgba = vec![255; 4 * pixels];
    for (row, out) in rgba.chunks_exact_mut(4 * w).enumerate() {
        for (x, pair) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let c = row / 2 * (w / 2) + x;
            let u = i32::from(u[c]) - 128;
            let v = i32::from(v[c]) - 128;
            let (r, g, b) = (409 * v, -100 * u - 208 * v, 516 * u);
            for (i, pixel) in pair.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let luma = 298 * (i32::from(y[row * w + 2 * x + i]) - 16) + 128;
                let byte = |delta: i32| ((luma + delta) >> 8).clamp(0, 255) as u8;
                pixel[..3].copy_from_slice(&[byte(r), byte(g), byte(b)]);
            }
        }
    }
    PreviewFrame {
        width,
        height,
        rgba,
    }
}

#[derive(Default)]
pub(super) struct Proxy {
    validated: Weak<Project>,
    shared: Shared,
    worker: Option<JoinHandle<()>>,
}

impl Proxy {
    pub(super) fn pause_fill(&mut self) {
        self.shared.0.lock().unwrap().cancel();
    }

    pub(super) fn preview_wait(&mut self, job: &PreviewJob) -> Option<PreviewFrame> {
        self.fetch(job, true)
    }

    #[cfg(test)]
    pub(super) fn preview(&mut self, job: &super::PreviewJob) -> Option<super::PreviewFrame> {
        self.fetch(job, false)
    }

    fn fetch(&mut self, job: &PreviewJob, wait: bool) -> Option<PreviewFrame> {
        if job.cancel.is_cancelled() {
            return None;
        }
        let target = (|| {
            if job.frame.0 < 0 {
                return None;
            }
            if !self.validated.ptr_eq(&Arc::downgrade(&job.project)) {
                timeline::validate(&job.project).ok()?;
                self.validated = Arc::downgrade(&job.project);
            }
            Source::at(job, false)
        })();
        let Some((source, at, _)) = target else {
            self.shared.0.lock().unwrap().cancel();
            return None;
        };
        if self.worker.is_none() {
            let shared = self.shared.clone();
            self.worker = Some(
                thread::Builder::new()
                    .name("monitor-proxy".into())
                    .spawn(move || worker(shared))
                    .ok()?,
            );
        }
        let size = source.size();
        let image = {
            let mut state = self.shared.0.lock().unwrap();
            let mut frame = state.lookup(source, at, wait);
            if state.pending {
                self.shared.1.notify_all();
            }
            // No repeated filesystem probes or timeline walks while waiting.
            // The short timeout observes cancellation even without a notification.
            // Starting the full compositor after 500 ms duplicated expensive 4K
            // GOP decoding. Replacement requests still cancel this wait promptly.
            let deadline = Instant::now() + Duration::from_secs(3);
            while wait
                && frame.is_none()
                && state.active.is_some()
                && !state.banks[0].rejected
                && !job.cancel.is_cancelled()
                && Instant::now() < deadline
            {
                state = self
                    .shared
                    .1
                    .wait_timeout(state, Duration::from_millis(4))
                    .unwrap()
                    .0;
                frame = state.banks[0].frames.get(&at).cloned();
            }
            frame?
        };
        (!job.cancel.is_cancelled()).then(|| rgba(size, &image))
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            {
                let mut state = self.shared.0.lock().unwrap();
                state.stop = true;
                state.cancel();
            }
            self.shared.1.notify_one();
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{PreviewFrame, PreviewJob},
        Proxy,
    };
    use crate::{
        media::{self, CancelToken, Toolchain},
        timeline::{AssetId, Clip, Effects, Frame, Project, Rate, SourceFrame},
    };
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // Each box stores one bit of the coded frame number, including across B-frames and GOPs.
    fn movie(name: &str, width: u32, frames: i64) -> (Fixture, PreviewJob) {
        let rate = Rate::new(30000, 1001).unwrap();
        movie_at_rate(name, width, frames, rate, rate)
    }

    fn movie_at_rate(
        name: &str,
        width: u32,
        frames: i64,
        native: Rate,
        project_rate: Rate,
    ) -> (Fixture, PreviewJob) {
        let tools = Toolchain::discover().unwrap();
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("proxy-{name}-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let fixture = Fixture(base.clone());
        let path = base.join("bits.mp4");
        let height = width * 9 / 16;
        let mut boxes = (0..12)
            .map(|i| {
                format!(
                    "drawbox=x={}:y=0:w={}:h=ih:color=white:t=fill:enable='bitand(n,{})'",
                    i * width / 12,
                    width / 12,
                    1 << i
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        if name == "anamorphic" {
            boxes.push_str(",setsar=4/3");
        }
        let output = Command::new(&tools.ffmpeg)
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!(
                "color=black:size={width}x{height}:rate={}/{}",
                native.num, native.den
            ))
            .args([
                "-vf",
                &boxes,
                "-frames:v",
                &frames.to_string(),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-threads",
                "2",
                "-preset",
                "ultrafast",
                "-bf",
                "3",
                "-g",
                "37",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut asset = media::probe_asset(&path, &tools, &CancelToken::default()).unwrap();
        asset.path = "bits.mp4".into();
        let mut project = Project::default();
        project.profile.width = width;
        project.profile.height = height;
        project.profile.frame_rate = project_rate;
        let project_frames = asset.duration_at(project_rate).unwrap().0;
        let id = AssetId::new("bits").unwrap();
        project.assets.insert(id.clone(), asset);
        project.tracks[0].clips.push(Clip {
            id: "clip".into(),
            asset_id: id,
            start: Frame(0),
            in_frame: SourceFrame::integer(0),
            out_frame: SourceFrame::integer(project_frames),
            speed: Rate::new(1, 1).unwrap(),
            effects: Effects::neutral(Frame(project_frames)),
        });
        (
            fixture,
            PreviewJob {
                generation: 1,
                revision: 1,
                request: 1,
                project: Arc::new(project),
                base,
                tools,
                frame: Frame(0),
                cancel: CancelToken::default(),
            },
        )
    }

    fn number(image: &PreviewFrame) -> i64 {
        let (w, h) = (image.width as usize, image.height as usize);
        assert!(w <= 480 && h <= 270);
        assert_eq!(image.rgba.len(), w * h * 4);
        let mut value = 0;
        for i in 0..12 {
            let pos = (h / 2 * w + (2 * i + 1) * w / 24) * 4;
            match image.rgba[pos..pos + 4] {
                [0..=32, 0..=32, 0..=32, 255] => {}
                [220..=255, 220..=255, 220..=255, 255] => value |= 1 << i,
                _ => panic!("ambiguous frame marker {i}"),
            }
        }
        value
    }

    fn wait(proxy: &mut Proxy, job: &PreviewJob) -> PreviewFrame {
        let start = Instant::now();
        loop {
            if let Some(image) = proxy.preview(job) {
                return image;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "miss at {:?}",
                job.frame
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    // Decode from the beginning without an input seek, copied PTS, or the proxy
    // decoder. This is the renderer's native-to-project fps stage and final hold.
    fn sequential_numbers(job: &PreviewJob) -> Vec<i64> {
        let p = &job.project.profile;
        let frames = job.project.duration().unwrap().0;
        let out = Command::new(&job.tools.ffmpeg)
            .args(["-nostdin", "-v", "error", "-filter_threads", "1", "-i"])
            .arg(job.base.join("bits.mp4"))
            .args(["-an", "-vf"])
            .arg(format!(
                "setpts=PTS-STARTPTS,fps={}/{},tpad=stop_mode=clone:stop={frames},trim=end_frame={frames},format=rgba",
                p.frame_rate.num, p.frame_rate.den
            ))
            .args(["-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stride = (p.width * p.height * 4) as usize;
        assert_eq!(out.stdout.len(), stride * frames as usize);
        out.stdout
            .chunks_exact(stride)
            .map(|rgba| {
                number(&PreviewFrame {
                    width: p.width,
                    height: p.height,
                    rgba: rgba.to_vec(),
                })
            })
            .collect()
    }

    fn wait_interactive(proxy: &mut Proxy, job: &PreviewJob) -> PreviewFrame {
        let start = Instant::now();
        loop {
            if let Some(image) = proxy.preview_wait(job) {
                return image;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "interactive miss at {:?}",
                job.frame
            );
        }
    }

    #[test]
    fn integer_speed_proxy_samples_the_trimmed_source_and_preserves_warm_frames() {
        for native in [30, 60] {
            let (_fixture, mut job) = movie_at_rate(
                &format!("speed-{native}"),
                192,
                native * 6 + 1,
                Rate::new(native as u32, 1).unwrap(),
                Rate::new(30, 1).unwrap(),
            );
            let expected = sequential_numbers(&job);
            let mut proxy = Proxy::default();
            job.frame = Frame(109);
            assert_eq!(number(&wait_interactive(&mut proxy, &job)), expected[109]);
            proxy.pause_fill();
            assert!(proxy.shared.0.lock().unwrap().active.is_none());
            let clip = &mut Arc::make_mut(&mut job.project).tracks[0].clips[0];
            clip.start = Frame(7);
            clip.in_frame = SourceFrame::integer(11);
            clip.out_frame = SourceFrame::integer(180);
            clip.speed = Rate::new(2, 1).unwrap();
            job.revision += 1;
            job.frame = Frame(56);
            assert_eq!(
                number(&proxy.preview(&job).expect("reuse source 109")),
                expected[109]
            );
            for local in [84, 0, 1, 83, 35] {
                job.frame = Frame(7 + local);
                let frame = wait_interactive(&mut proxy, &job);
                assert_eq!(number(&frame), expected[(11 + local * 2) as usize]);
            }
        }
    }

    #[test]
    fn ntsc_double_speed_keeps_the_exact_source_phase_after_a_late_seek() {
        use crate::render::timeline;
        let rate = Rate::new(30000, 1001).unwrap();
        let (_fixture, mut job) = movie_at_rate("ntsc-double", 192, 303, rate, rate);
        let p = Arc::make_mut(&mut job.project);
        let c = &mut p.tracks[0].clips[0];
        c.in_frame = SourceFrame::integer(9);
        c.speed = Rate::new(2, 1).unwrap();
        let plan = timeline::compile(p, &job.base).unwrap();
        let video = plan.video_job(&job.tools, Frame(98)).unwrap();
        assert!(
            video
                .args
                .windows(2)
                .any(|a| a[0] == "-ss" && a[1] == "5.005")
        );
        let bytes = media::run(&video, &job.cancel).unwrap().stdout;
        let (frames, rest) = bytes.as_chunks::<{ 192 * 108 * 4 }>();
        assert!(rest.is_empty());
        assert_eq!(frames.len(), 49);
        for (local, rgba) in frames.iter().enumerate() {
            let picture = PreviewFrame {
                width: 192,
                height: 108,
                rgba: rgba.to_vec(),
            };
            assert_eq!(number(&picture), 205 + 2 * local as i64);
        }
    }

    #[test]
    fn fast_forward_video_and_filtered_scrub_match_sequential_pictures_at_odd_cuts() {
        use crate::render::timeline;
        for native in [30, 60] {
            let (_fixture, mut job) = movie_at_rate(
                &format!("speed-suffix-{native}"),
                192,
                native * 6 + 1,
                Rate::new(native as u32, 1).unwrap(),
                Rate::new(30, 1).unwrap(),
            );
            let p = Arc::make_mut(&mut job.project);
            let clip = &mut p.tracks[0].clips[0];
            clip.in_frame = SourceFrame::integer(11);
            clip.out_frame = SourceFrame::integer(180);
            clip.speed = Rate::new(2, 1).unwrap();
            clip.effects.grayscale = true;
            clip.effects.length = Frame(85);
            clip.effects.fade_out = Frame(12);
            let plan = timeline::compile(p, &job.base).unwrap();
            let decode = |spec| media::run(&spec, &job.cancel).unwrap().stdout;
            let full = decode(plan.video_job(&job.tools, Frame(0)).unwrap());
            let stride = 192 * 108 * 4;
            assert_eq!(full.len(), stride * 85);
            for at in [25, 37, 54, 55, 83, 84] {
                job.frame = Frame(at);
                let video = plan.video_job(&job.tools, job.frame).unwrap();
                assert!(video.args.iter().any(|a| a == "-ss"));
                let expected = &full[at as usize * stride..];
                assert!(decode(video) == expected, "2x playback {native} at {at}");
                assert!(super::verified_scrub(&job, &plan.inputs()[0]));
                let preview = decode(plan.grid_scrub_job(&job.tools, at).unwrap());
                assert_eq!(preview.len(), expected.len().min(stride * 30));
                assert!(expected.starts_with(&preview), "2x scrub {native} at {at}");
            }
        }
    }

    #[test]
    fn filtered_scrub_matches_original_render_across_keyframes_and_partial_tail() {
        use crate::render::timeline;
        for native in [30, 60] {
            let (_fixture, mut job) = movie_at_rate(
                &format!("filtered-{native}"),
                192,
                native * 4 + 1,
                Rate::new(native as u32, 1).unwrap(),
                Rate::new(30, 1).unwrap(),
            );
            let p = Arc::make_mut(&mut job.project);
            let clip = &mut p.tracks[0].clips[0];
            clip.start = Frame(5);
            clip.in_frame = SourceFrame::integer(11);
            clip.effects.offset = Frame(11);
            clip.effects.grayscale = true;
            clip.effects.fade_out = Frame(8);
            let plan = timeline::compile(p, &job.base).unwrap();
            for at in [24, 25, 29, 54, 55, 82, 84, 110, 114] {
                job.frame = Frame(at);
                assert!(super::verified_scrub(&job, &plan.inputs()[0]));
                let reference =
                    timeline::preview(&plan, &job.tools, job.frame, &job.cancel).unwrap();
                let args = plan.grid_scrub_job(&job.tools, at).unwrap();
                let bytes = media::run(&args, &job.cancel).unwrap().stdout;
                assert!(bytes.starts_with(&reference.rgba), "{native} fps at {at}");
            }
            assert!(!super::verified_scrub(&job, &job.base.join("other.mp4")));
            job.cancel.cancel();
            assert!(!super::verified_scrub(&job, &plan.inputs()[0]));
        }
    }

    #[test]
    fn integer_cfr_decimation_matches_sequential_sampling_through_seeks_and_trimmed_cuts() {
        let cases = [
            (60, 1, 30, 1, 127),
            (60, 1, 30, 1, 128),
            (90, 1, 30, 1, 127),
            (90, 1, 30, 1, 128),
            (90, 1, 30, 1, 129),
            (60000, 1001, 30000, 1001, 2403),
        ];
        for (index, (nn, nd, pn, pd, native_frames)) in cases.into_iter().enumerate() {
            let (_fixture, mut job) = movie_at_rate(
                &format!("decimate-{index}"),
                192,
                native_frames,
                Rate::new(nn, nd).unwrap(),
                Rate::new(pn, pd).unwrap(),
            );
            let expected = sequential_numbers(&job);
            let frames = expected.len() as i64;
            let mut proxy = Proxy::default();
            for n in [
                frames - 1,
                0,
                frames / 2,
                31,
                frames - 2,
                3,
                frames / 2 + 1,
                37,
            ] {
                job.frame = Frame(n);
                assert_eq!(
                    number(&wait_interactive(&mut proxy, &job)),
                    expected[n as usize],
                    "case {index}, project frame {n}"
                );
            }
            // A split and source trim change the timeline snapshot while keeping
            // the already decoded project-grid frame in the same source bank.
            job.revision += 1;
            let clips = &mut Arc::make_mut(&mut job.project).tracks[0].clips;
            let mut right = clips[0].clone();
            clips[0].out_frame = SourceFrame::integer(20);
            right.id = "trimmed-right".into();
            right.start = Frame(20);
            right.in_frame = SourceFrame::integer(37);
            right.effects.offset = Frame(37);
            clips.push(right);
            job.frame = Frame(20);
            assert_eq!(
                number(
                    &proxy
                        .preview(&job)
                        .expect("trimmed cut reuses cached frame")
                ),
                expected[37]
            );
            for local in [frames - 38, 0, 1] {
                job.frame = Frame(20 + local);
                assert_eq!(
                    number(&wait_interactive(&mut proxy, &job)),
                    expected[(37 + local) as usize],
                    "case {index}, trimmed frame {local}"
                );
            }
        }
    }

    #[test]
    fn neutral_picture_cache_accepts_audio_bypass_and_inactive_effect_edits() {
        let (_fixture, mut job) = movie("picture-eligibility", 192, 120);
        let original = job.project.clone();
        let mut proxy = Proxy::default();
        job.frame = Frame(11);
        assert_eq!(number(&wait_interactive(&mut proxy, &job)), 11);
        let accepted: &[fn(&mut Project)] = &[
            |p| p.tracks[0].clips[0].effects.volume.value = -6000,
            |p| {
                let effects = &mut p.tracks[0].clips[0].effects;
                effects.enabled = false;
                effects.opacity.value = 400_000;
                effects.rotation.value = 90_000;
                effects.fade_out = Frame(10);
            },
            |p| {
                let mut future = p.tracks[0].clips[0].clone();
                p.tracks[0].clips[0].out_frame = SourceFrame::integer(50);
                future.id = "future-effect".into();
                future.start = Frame(70);
                future.out_frame = SourceFrame::integer(50);
                future.effects.opacity.value = 500_000;
                p.tracks[0].clips.push(future);
            },
        ];
        for edit in accepted {
            let mut project = (*original).clone();
            edit(&mut project);
            job.project = Arc::new(project);
            job.revision += 1;
            assert_eq!(
                number(
                    &proxy
                        .preview(&job)
                        .expect("unchanged visible picture stays cached")
                ),
                11
            );
        }
        let rejected: &[fn(&mut Project)] = &[
            |p| p.tracks[0].clips[0].effects.opacity.value = 500_000,
            |p| {
                let mut overlay = p.tracks[0].clips[0].clone();
                overlay.id = "active-overlay".into();
                p.tracks[0].clips.push(overlay);
            },
        ];
        for edit in rejected {
            let mut project = (*original).clone();
            edit(&mut project);
            job.project = Arc::new(project);
            job.revision += 1;
            assert!(proxy.preview(&job).is_none());
        }
    }

    #[test]
    fn exact_reverse_after_background_fill_and_reuse_across_trimmed_cut() {
        let (_fixture, mut job) = movie("cuts", 768, 97);
        let mut proxy = Proxy::default();
        assert!(proxy.preview(&job).is_none());
        job.frame = Frame(96);
        let last = wait(&mut proxy, &job);
        assert_eq!((last.width, last.height), (480, 270));
        for n in (0..97).rev() {
            job.frame = Frame(n);
            assert_eq!(number(&proxy.preview(&job).expect("warm frame")), n);
        }
        job.revision += 1;
        let clips = &mut Arc::make_mut(&mut job.project).tracks[0].clips;
        let mut right = clips[0].clone();
        clips[0].out_frame = SourceFrame::integer(20);
        right.id = "right".into();
        right.start = Frame(20);
        right.in_frame = SourceFrame::integer(37);
        right.effects.offset = Frame(37);
        clips.push(right);
        job.frame = Frame(20);
        assert_eq!(number(&proxy.preview(&job).expect("same source")), 37);
        let source = job.base.join("bits.mp4");
        fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .unwrap()
            .set_len(0)
            .unwrap();
        assert!(proxy.preview(&job).is_none());
    }

    #[test]
    fn first_delivery_normalizes_anamorphic_source_to_different_project_canvas() {
        let (_fixture, mut job) = movie("anamorphic", 768, 120);
        let p = Arc::make_mut(&mut job.project);
        p.profile.width = 1280;
        p.profile.height = 720;
        let mut proxy = Proxy::default();
        for frame in [67, 0, 119, 37] {
            job.frame = Frame(frame);
            let image = proxy
                .preview_wait(&job)
                .expect("requested proxy before full decode");
            assert_eq!((image.width, image.height), (480, 270));
            assert_eq!(number(&image), frame);
            let top_center = 240 * 4;
            assert_eq!(&image.rgba[top_center..top_center + 4], &[0, 0, 0, 255]);
        }
        job.cancel.cancel();
        assert!(proxy.preview_wait(&job).is_none());
    }

    #[test]
    fn long_fractional_movie_seeks_both_directions_without_shifting_the_grid() {
        let (_fixture, mut job) = movie("seek", 192, 2350);
        let mut proxy = Proxy::default();
        for n in [1941, 2349, 0, 31, 1240, 1239] {
            job.frame = Frame(n);
            assert_eq!(number(&wait(&mut proxy, &job)), n);
        }
        job.cancel.cancel();
        assert!(proxy.preview(&job).is_none());
        let shared = Arc::downgrade(&proxy.shared);
        drop(proxy);
        assert!(shared.upgrade().is_none(), "background fill survived drop");
    }

    #[test]
    fn rejects_irregular_pts_even_if_all_stream_rates_and_durations_match() {
        let (_fixture, job) = movie("pts", 192, 40);
        let (source, _, _) = super::Source::at(&job, false).unwrap();
        let out = Command::new(&job.tools.ffprobe)
            .args([
                "-v",
                "error",
                "-show_streams",
                "-show_entries",
                "format=start_time:packet=pts",
                "-of",
                "json",
                "-i",
            ])
            .arg(&source.media.path)
            .output()
            .unwrap();
        let metadata: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let window = source.window(0);
        assert!(source.matches_probe(&metadata, &window));
        for (pointer, value) in [
            ("/streams/0/sample_aspect_ratio", serde_json::json!("0:1")),
            ("/streams/0/pix_fmt", serde_json::json!("yuva420p")),
            ("/streams/0/start_pts", serde_json::json!(1)),
            ("/streams/0/tags", serde_json::json!({"rotate":"180"})),
            ("/streams/0/r_frame_rate", serde_json::json!("30/1")),
            ("/packets/6/pts", serde_json::json!(1)),
            ("/packets/6/pts", metadata["packets"][7]["pts"].clone()),
        ] {
            let mut changed = metadata.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            assert!(
                !source.matches_probe(&changed, &window),
                "accepted {pointer}"
            );
        }
    }

    #[test]
    fn ineligible_projects_and_synthetic_tools_never_start_a_worker() {
        let (_fixture, mut job) = movie("guard", 192, 12);
        let original = job.project.clone();
        let mut proxy = Proxy::default();
        let edits: &[fn(&mut Project)] = &[
            |p| p.tracks[0].hidden = true,
            |p| p.tracks[0].clips[0].start = Frame(1),
            |p| p.tracks[0].clips[0].speed = Rate::new(3, 2).unwrap(),
            |p| p.tracks[0].clips[0].in_frame = SourceFrame::new(1, 2).unwrap(),
            |p| p.tracks[0].clips[0].effects.opacity.value = 900_000,
            |p| p.tracks[0].clips[0].effects.fade_out = Frame(1),
            |p| p.assets.values_mut().next().unwrap().still_image = true,
            |p| p.profile.frame_rate = Rate::new(30, 1).unwrap(),
            |p| {
                let mut clip = p.tracks[0].clips[0].clone();
                clip.id = "overlay".into();
                p.tracks[0].clips.push(clip);
            },
            |p| {
                let mut track = crate::timeline::SubtitleTrack::new("cc", "CC");
                track.cues.push(crate::timeline::SubtitleCue {
                    id: "caption".into(),
                    start: Frame(0),
                    end: Frame(5),
                    text: "hello".into(),
                    style: Default::default(),
                });
                p.subtitle_tracks.push(track);
            },
        ];
        for edit in edits {
            let mut project = (*original).clone();
            edit(&mut project);
            job.project = Arc::new(project);
            assert!(proxy.preview(&job).is_none() && proxy.worker.is_none());
        }
        job.project = original;
        job.tools.ffprobe = "unused".into();
        assert!(proxy.preview(&job).is_none() && proxy.worker.is_none());
    }

    #[test]
    #[ignore = "requires scripts/bench/fixture.py and editor_compare::prepare_projects"]
    fn benchmark_twenty_cuts() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/compare");
        let mut doc: serde_json::Value =
            serde_json::from_slice(&fs::read(base.join("rush-20.json")).unwrap()).unwrap();
        let mut job = PreviewJob {
            generation: 1,
            revision: 1,
            request: 1,
            project: Arc::new(serde_json::from_value(doc["project"].take()).unwrap()),
            base,
            tools: Toolchain::discover().unwrap(),
            frame: Frame(0),
            cancel: CancelToken::default(),
        };
        let mut proxy = Proxy::default();
        let start = Instant::now();
        assert!(proxy.preview(&job).is_none());
        job.frame = Frame(599);
        let last = wait(&mut proxy, &job);
        let fill = start.elapsed();
        assert_eq!((last.width, last.height), (480, 270));
        let start = Instant::now();
        for n in (0..600).rev() {
            job.frame = Frame(n);
            let image = proxy.preview(&job).expect("warm proxy");
            let actual = (0..10).fold(0, |v, bit| {
                let pos = 4 * (135 * 480 + (2 * bit + 1) * 480 / 20);
                v | ((image.rgba[pos] > 128) as i64) << bit
            });
            assert_eq!(actual, n);
        }
        eprintln!(
            "600-frame fill: {fill:?}; warm mean: {:?}",
            start.elapsed() / 600
        );
    }
}
