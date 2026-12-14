use super::AnalysisError;
use crate::{
    domain::{AudioInfo, VideoInfo},
    media::{CancelToken, JobSpec, Toolchain},
    timeline::Asset,
};
use std::{
    io::Read,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

pub const SAMPLE_RATE: u32 = 48000;
pub const MAX_BINS: usize = 65536;
pub const MAX_FRAMES: u64 = 24 * 60 * 60 * 48000;
const DEADLINE: Duration = Duration::from_secs(30 * 60);
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceKey {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
    audio: AudioInfo,
    video: Option<VideoInfo>,
    version: u32,
}
#[derive(Clone, Debug)]
pub struct AudioSource {
    key: SourceKey,
    root: PathBuf,
    relative: PathBuf,
    origin: i64,
}
impl AudioSource {
    pub fn resolve(
        asset: &Asset,
        base: &Path,
        cancel: &CancelToken,
    ) -> Result<Self, AnalysisError> {
        if cancel.is_cancelled() {
            return Err(AnalysisError::Cancelled);
        }
        let audio = asset
            .audio
            .clone()
            .ok_or_else(|| AnalysisError::Invalid("source has no audio".into()))?;
        let invalid =
            || AnalysisError::Invalid("source must be a portable descendant regular file".into());
        let spelling = asset.path.to_str().ok_or_else(invalid)?;
        if spelling.is_empty()
            || spelling.contains([':', '\0'])
            || (!cfg!(windows) && spelling.contains('\\'))
            || asset
                .path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(invalid());
        }
        if audio.sample_rate == 0
            || audio.channels == 0
            || audio.time_base.num == 0
            || audio.time_base.den == 0
            || asset.duration.0 <= 0
            || asset.duration_rate.num == 0
            || asset.duration_rate.den == 0
        {
            return Err(AnalysisError::Invalid(
                "invalid source audio metadata".into(),
            ));
        }
        if i128::from(asset.duration.0) * i128::from(asset.duration_rate.den)
            > 86400 * i128::from(asset.duration_rate.num)
        {
            return Err(AnalysisError::Limit("source exceeds 24 hours"));
        }
        let root = base.canonicalize()?;
        let path = root.join(&asset.path).canonicalize()?;
        if !path.starts_with(&root) || path == root {
            return Err(invalid());
        }
        let metadata = path.metadata()?;
        if !metadata.is_file() {
            return Err(invalid());
        }
        let origin = if let Some(v) = &asset.video {
            if v.time_base.den == 0 || v.time_base.num == 0 {
                return Err(AnalysisError::Invalid("invalid video clock".into()));
            }
            let n = (i128::from(audio.start_pts) * i128::from(audio.time_base.num))
                .checked_mul(i128::from(v.time_base.den))
                .and_then(|a| {
                    (i128::from(v.start_pts) * i128::from(v.time_base.num))
                        .checked_mul(i128::from(audio.time_base.den))
                        .and_then(|b| a.checked_sub(b))
                })
                .and_then(|x| x.checked_mul(48000))
                .ok_or(AnalysisError::Limit("audio origin overflow"))?;
            let d = i128::from(audio.time_base.den) * i128::from(v.time_base.den);
            let magnitude = n
                .checked_abs()
                .and_then(|x| x.checked_add(d / 2))
                .ok_or(AnalysisError::Limit("audio origin overflow"))?
                / d;
            let rounded = if n >= 0 { magnitude } else { -magnitude };
            i64::try_from(rounded).map_err(|_| AnalysisError::Limit("audio origin overflow"))?
        } else {
            0
        };
        if cancel.is_cancelled() {
            return Err(AnalysisError::Cancelled);
        }
        Ok(Self {
            key: SourceKey {
                path,
                len: metadata.len(),
                modified: metadata.modified()?,
                audio,
                video: asset.video.clone(),
                version: 1,
            },
            root,
            relative: asset.path.clone(),
            origin,
        })
    }
    pub fn key(&self) -> &SourceKey {
        &self.key
    }
    fn fresh(&self) -> Result<(), AnalysisError> {
        let current = self.root.join(&self.relative).canonicalize()?;
        if current == self.root || !current.starts_with(&self.root) || current != self.key.path {
            return Err(AnalysisError::Invalid(
                "source canonical path changed during analysis".into(),
            ));
        }
        let m = current.metadata()?;
        if !m.is_file() || m.len() != self.key.len || m.modified()? != self.key.modified {
            return Err(AnalysisError::Invalid(
                "source changed during analysis".into(),
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Peak {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
}
#[derive(Debug)]
pub struct PcmEnvelope {
    pub sample_rate: u32,
    pub frames_per_bucket: u32,
    pub decoded_frames: u64,
    pub bins: Vec<[Peak; 2]>,
    pub nonfinite_samples: u64,
}
#[derive(Debug)]
pub struct Waveform {
    pub key: SourceKey,
    pub sample_rate: u32,
    pub frames_per_bucket: u32,
    pub decoded_frames: u64,
    pub bins: Vec<[Peak; 2]>,
    pub source_origin_samples: i64,
    pub nonfinite_samples: u64,
}
#[derive(Clone, Copy)]
struct Acc {
    min: [f32; 2],
    max: [f32; 2],
    squares: [f64; 2],
    count: u64,
}
impl Acc {
    fn empty() -> Self {
        Self {
            min: [f32::INFINITY; 2],
            max: [f32::NEG_INFINITY; 2],
            squares: [0.; 2],
            count: 0,
        }
    }
    fn add(&mut self, v: [f32; 2]) {
        for (i, x) in v.into_iter().enumerate() {
            self.min[i] = self.min[i].min(x);
            self.max[i] = self.max[i].max(x);
            self.squares[i] += f64::from(x) * f64::from(x);
        }
        self.count += 1;
    }
    fn merge(self, b: Self) -> Self {
        Self {
            min: [self.min[0].min(b.min[0]), self.min[1].min(b.min[1])],
            max: [self.max[0].max(b.max[0]), self.max[1].max(b.max[1])],
            squares: [
                self.squares[0] + b.squares[0],
                self.squares[1] + b.squares[1],
            ],
            count: self.count + b.count,
        }
    }
    fn peaks(self) -> [Peak; 2] {
        std::array::from_fn(|i| Peak {
            min: self.min[i],
            max: self.max[i],
            rms: (self.squares[i] / self.count as f64).sqrt() as f32,
        })
    }
}
pub fn reduce_pcm(
    mut reader: impl Read,
    cancel: &CancelToken,
) -> Result<PcmEnvelope, AnalysisError> {
    let started = Instant::now();
    let mut bins: Vec<Acc> = Vec::with_capacity(MAX_BINS);
    let mut acc = Acc::empty();
    let mut width = 256u32;
    let mut frames = 0u64;
    let mut nonfinite = 0u64;
    let mut buffer = [0u8; 8192];
    let mut carry = [0u8; 8];
    let mut used = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(AnalysisError::Cancelled);
        }
        if started.elapsed() >= DEADLINE {
            return Err(AnalysisError::TimedOut);
        }
        let n = match reader.read(&mut buffer) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            x => x?,
        };
        if n == 0 {
            break;
        }
        for &byte in &buffer[..n] {
            carry[used] = byte;
            used += 1;
            if used != 8 {
                continue;
            }
            used = 0;
            if frames >= MAX_FRAMES {
                return Err(AnalysisError::Limit("decoded audio exceeds 24 hours"));
            }
            if bins.len() == MAX_BINS {
                for i in 0..MAX_BINS / 2 {
                    bins[i] = bins[2 * i].merge(bins[2 * i + 1]);
                }
                bins.truncate(MAX_BINS / 2);
                width = width
                    .checked_mul(2)
                    .ok_or(AnalysisError::Limit("bucket width overflow"))?;
            }
            let mut v = [
                f32::from_le_bytes(carry[..4].try_into().unwrap()),
                f32::from_le_bytes(carry[4..].try_into().unwrap()),
            ];
            for x in &mut v {
                if !x.is_finite() {
                    *x = 0.;
                    nonfinite += 1;
                }
            }
            acc.add(v);
            frames = frames
                .checked_add(1)
                .ok_or(AnalysisError::Limit("frame count overflow"))?;
            if acc.count == u64::from(width) {
                bins.push(acc);
                acc = Acc::empty();
            }
        }
    }
    if used != 0 {
        return Err(AnalysisError::Invalid(
            "trailing incomplete stereo PCM frame".into(),
        ));
    }
    if frames == 0 {
        return Err(AnalysisError::Invalid("empty decoded audio".into()));
    }
    if acc.count > 0 {
        bins.push(acc)
    }
    let peaks = bins.iter().copied().map(Acc::peaks).collect();
    Ok(PcmEnvelope {
        sample_rate: SAMPLE_RATE,
        frames_per_bucket: width,
        decoded_frames: frames,
        bins: peaks,
        nonfinite_samples: nonfinite,
    })
}
pub fn waveform_job(source: &AudioSource, tools: &Toolchain) -> Result<JobSpec, AnalysisError> {
    source.fresh()?;
    let mut args: Vec<std::ffi::OsString> = [
        "-hide_banner",
        "-v",
        "error",
        "-nostdin",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    args.push(source.key.path.as_os_str().into());
    args.extend([
        "-map".into(),
        format!("0:{}", source.key.audio.stream_index).into(),
    ]);
    args.extend(
        [
            "-vn",
            "-sn",
            "-dn",
            "-ac",
            "2",
            "-ar",
            "48000",
            "-c:a",
            "pcm_f32le",
            "-f",
            "f32le",
            "pipe:1",
        ]
        .into_iter()
        .map(std::ffi::OsString::from),
    );
    Ok(JobSpec {
        executable: tools.ffmpeg.clone(),
        args,
    })
}
pub fn extract_waveform(
    source: &AudioSource,
    tools: &Toolchain,
    cancel: &CancelToken,
) -> Result<Waveform, AnalysisError> {
    if cancel.is_cancelled() {
        return Err(AnalysisError::Cancelled);
    }
    let job = waveform_job(source, tools)?;
    let e = super::process::run_reducer(
        &job,
        cancel,
        super::process::StreamLimits {
            stdout_bytes: MAX_FRAMES * 8,
            deadline: DEADLINE,
        },
        |reader, c| reduce_pcm(reader, &c),
    )?;
    source.fresh()?;
    if cancel.is_cancelled() {
        return Err(AnalysisError::Cancelled);
    }
    Ok(Waveform {
        key: source.key.clone(),
        sample_rate: e.sample_rate,
        frames_per_bucket: e.frames_per_bucket,
        decoded_frames: e.decoded_frames,
        bins: e.bins,
        source_origin_samples: source.origin,
        nonfinite_samples: e.nonfinite_samples,
    })
}
