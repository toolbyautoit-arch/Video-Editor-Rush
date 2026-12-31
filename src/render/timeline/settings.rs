//! Explicit encoding policy for the shared timeline compositor.
//!
//! Quality tiers are encoder-specific targets, not cross-encoder equivalence or
//! source identity. FFV1 preserves the rendered RGBA/PCM master, not source HDR,
//! metadata, bit depth, or pixels discarded by the project compositor.
use super::{ExportOptions, ExportPreset};
use crate::render::RenderError;
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportContainer {
    Mp4,
    WebM,
    Matroska,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Vp9,
    Ffv1,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncodingBackend {
    Cpu,
    Nvenc,
    Qsv,
    Amf,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportQuality {
    Standard,
    High,
    VisuallyLossless,
    /// FFV1 rendered master, or native 8-bit 4:2:0 video on H.264 NVENC.
    Lossless,
    Quantizer(u8),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportSettings {
    pub container: ExportContainer,
    pub video_codec: VideoCodec,
    pub backend: EncodingBackend,
    pub quality: ExportQuality,
    pub audio_bitrate_kbps: u32,
}
impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            container: ExportContainer::Mp4,
            video_codec: VideoCodec::H264,
            backend: EncodingBackend::Cpu,
            quality: ExportQuality::High,
            audio_bitrate_kbps: 320,
        }
    }
}
impl From<ExportOptions> for ExportSettings {
    fn from(options: ExportOptions) -> Self {
        let (container, video_codec) = match options.preset {
            ExportPreset::H264Mp4 => (ExportContainer::Mp4, VideoCodec::H264),
            ExportPreset::HevcMp4 => (ExportContainer::Mp4, VideoCodec::Hevc),
            ExportPreset::Vp9Webm => (ExportContainer::WebM, VideoCodec::Vp9),
        };
        Self {
            container,
            video_codec,
            backend: EncodingBackend::Cpu,
            quality: ExportQuality::Quantizer(options.crf),
            audio_bitrate_kbps: options.audio_bitrate_kbps,
        }
    }
}
impl ExportSettings {
    pub fn validate(&self) -> Result<(), RenderError> {
        use {EncodingBackend as B, ExportContainer as C, ExportQuality as Q, VideoCodec as V};
        let supported = matches!(
            (self.container, self.video_codec, self.backend),
            (C::Mp4, V::H264 | V::Hevc, _)
                | (C::WebM, V::Vp9, B::Cpu)
                | (C::Matroska, V::Ffv1, B::Cpu)
        );
        if !supported {
            return Err(RenderError::Invalid(format!(
                "unsupported container/codec/backend: {:?}/{:?}/{:?}",
                self.container, self.video_codec, self.backend
            )));
        }
        if self.video_codec == V::Ffv1 {
            return if self.quality == Q::Lossless {
                // PCM has no bitrate control; the UI's lossy-audio draft is ignored.
                Ok(())
            } else {
                Err(RenderError::Invalid(
                    "FFV1 requires Lossless rendered-master quality".into(),
                ))
            };
        }
        if self.source_lossless() {
            return if (32..=512).contains(&self.audio_bitrate_kbps) {
                Ok(())
            } else {
                Err(RenderError::Invalid(
                    "AAC bitrate must be 32..=512 kbps".into(),
                ))
            };
        }
        let maximum = if self.video_codec == V::Vp9 { 63 } else { 51 };
        let minimum = u8::from(self.backend != B::Cpu);
        let quantizer = self.quality_value().ok_or_else(|| {
            RenderError::Invalid("Lossless requires H.264 NVENC or Matroska/FFV1/CPU".into())
        })?;
        if !(minimum..=maximum).contains(&quantizer)
            || !(32..=512).contains(&self.audio_bitrate_kbps)
        {
            let metric = if self.backend == B::Cpu {
                "CRF"
            } else {
                "quantizer"
            };
            return Err(RenderError::Invalid(format!(
                "{metric} must be {minimum}..={maximum}; audio bitrate must be 32..=512 kbps"
            )));
        }
        Ok(())
    }
    pub fn source_lossless(&self) -> bool {
        self.video_codec == VideoCodec::H264
            && self.backend == EncodingBackend::Nvenc
            && self.quality == ExportQuality::Lossless
    }
    /// Exact selected encoder. Invalid combinations are rejected by `validate`;
    /// an empty name for an unsupported pair is never an automatic CPU fallback.
    pub fn encoder_name(&self) -> &'static str {
        use {EncodingBackend as B, VideoCodec as V};
        match (self.video_codec, self.backend) {
            (V::H264, B::Cpu) => "libx264",
            (V::Hevc, B::Cpu) => "libx265",
            (V::Vp9, B::Cpu) => "libvpx-vp9",
            (V::Ffv1, B::Cpu) => "ffv1",
            (V::H264, B::Nvenc) => "h264_nvenc",
            (V::Hevc, B::Nvenc) => "hevc_nvenc",
            (V::H264, B::Qsv) => "h264_qsv",
            (V::Hevc, B::Qsv) => "hevc_qsv",
            (V::H264, B::Amf) => "h264_amf",
            (V::Hevc, B::Amf) => "hevc_amf",
            _ => "",
        }
    }
    pub fn quality_value(&self) -> Option<u8> {
        match self.quality {
            ExportQuality::Standard => Some(if self.backend == EncodingBackend::Cpu {
                20
            } else {
                23
            }),
            ExportQuality::High => Some(18),
            ExportQuality::VisuallyLossless => Some(14),
            ExportQuality::Quantizer(value) => Some(value),
            ExportQuality::Lossless => None,
        }
    }
    pub fn file_extension(&self) -> &'static str {
        match self.container {
            ExportContainer::Mp4 => "mp4",
            ExportContainer::WebM => "webm",
            ExportContainer::Matroska => "mkv",
        }
    }
    /// Video-only output arguments, also used by runtime initialization probes.
    pub fn video_args(&self) -> Result<Vec<OsString>, RenderError> {
        self.video_args_for_input(false)
    }

    pub(super) fn video_args_for_input(
        &self,
        cuda_frames: bool,
    ) -> Result<Vec<OsString>, RenderError> {
        use {EncodingBackend as B, VideoCodec as V};
        self.validate()?;
        let mut args: Vec<OsString> = ["-c:v", self.encoder_name(), "-threads", "2"]
            .into_iter()
            .map(Into::into)
            .collect();
        if self.video_codec == V::Ffv1 {
            args.extend([
                "-pix_fmt".into(),
                "bgra".into(),
                "-level".into(),
                "3".into(),
            ]);
            return Ok(args);
        }
        let q = self.quality_value().unwrap_or(0).to_string();
        let pixel = if cuda_frames && self.backend == B::Nvenc {
            "cuda"
        } else if matches!(self.backend, B::Qsv | B::Amf) {
            "nv12"
        } else {
            "yuv420p"
        };
        args.extend(["-pix_fmt".into(), pixel.into()]);
        match self.backend {
            B::Cpu => {
                args.extend(["-crf".into(), q.into()]);
                match self.video_codec {
                    V::H264 | V::Hevc => args.extend(["-preset".into(), "medium".into()]),
                    V::Vp9 => args.extend([
                        "-b:v".into(),
                        "0".into(),
                        "-row-mt".into(),
                        "1".into(),
                        "-cpu-used".into(),
                        "4".into(),
                    ]),
                    V::Ffv1 => unreachable!("handled master"),
                }
                if self.video_codec == V::Hevc {
                    args.extend([
                        "-x265-params".into(),
                        "pools=none:frame-threads=2:log-level=error".into(),
                    ]);
                }
            }
            B::Nvenc => args.extend([
                "-preset".into(),
                "p5".into(),
                "-tune".into(),
                if self.source_lossless() {
                    "lossless"
                } else {
                    "hq"
                }
                .into(),
                "-rc".into(),
                "constqp".into(),
                "-qp".into(),
                q.into(),
            ]),
            B::Qsv => args.extend([
                "-preset".into(),
                "slow".into(),
                "-global_quality".into(),
                q.into(),
            ]),
            B::Amf => {
                args.extend([
                    "-quality".into(),
                    "quality".into(),
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    q.clone().into(),
                    "-qp_p".into(),
                    q.clone().into(),
                ]);
                if self.video_codec == V::H264 {
                    args.extend(["-qp_b".into(), q.into()]);
                }
            }
        }
        if self.video_codec == V::Hevc {
            args.extend(["-tag:v".into(), "hvc1".into()]);
        }
        Ok(args)
    }
}
