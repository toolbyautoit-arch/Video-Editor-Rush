use shotcut::{
    analysis::{AnalysisError, reduce_pcm},
    media::CancelToken,
};
use std::io::{self, Read};
fn pcm(frames: &[[f32; 2]]) -> Vec<u8> {
    frames
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}
struct Fragment {
    data: Vec<u8>,
    at: usize,
}
impl Read for Fragment {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let n = 3.min(dst.len()).min(self.data.len() - self.at);
        dst[..n].copy_from_slice(&self.data[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
#[test]
fn fragmented_exact_stereo_and_partial_bucket() {
    let data = pcm(&[[1., -2.], [-1., 2.], [0., 0.]]);
    let e = reduce_pcm(Fragment { data, at: 0 }, &CancelToken::default()).unwrap();
    assert_eq!(
        (
            e.sample_rate,
            e.frames_per_bucket,
            e.decoded_frames,
            e.bins.len()
        ),
        (48000, 256, 3, 1)
    );
    assert_eq!((e.bins[0][0].min, e.bins[0][0].max), (-1., 1.));
    assert!((e.bins[0][0].rms - (2f32 / 3.).sqrt()).abs() < 1e-6);
    assert_eq!((e.bins[0][1].min, e.bins[0][1].max), (-2., 2.));
    assert!((e.bins[0][1].rms - (8f32 / 3.).sqrt()).abs() < 1e-6);
}
#[test]
fn invalid_empty_trailing_nonfinite_and_cancel() {
    let c = CancelToken::default();
    assert!(matches!(
        reduce_pcm(&[][..], &c),
        Err(AnalysisError::Invalid(_))
    ));
    assert!(matches!(
        reduce_pcm(&[0u8; 7][..], &c),
        Err(AnalysisError::Invalid(_))
    ));
    let e = reduce_pcm(&pcm(&[[f32::NAN, f32::INFINITY]])[..], &c).unwrap();
    assert_eq!(e.nonfinite_samples, 2);
    assert_eq!(e.bins[0][0].rms, 0.);
    c.cancel();
    assert!(matches!(
        reduce_pcm(&[][..], &c),
        Err(AnalysisError::Cancelled)
    ));
}
struct Impulses {
    frame: u64,
    total: u64,
}
impl Read for Impulses {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let n = (dst.len() / 8).min((self.total - self.frame) as usize);
        for chunk in dst[..n * 8].as_chunks_mut::<8>().0 {
            let v = if self.frame == 16_777_216 { 2f32 } else { 0. };
            chunk[..4].copy_from_slice(&v.to_le_bytes());
            chunk[4..].copy_from_slice(&(-v).to_le_bytes());
            self.frame += 1;
        }
        Ok(n * 8)
    }
}
#[test]
fn compaction_preserves_first_post_boundary_impulse_and_counts() {
    let e = reduce_pcm(
        Impulses {
            frame: 0,
            total: 16_777_217,
        },
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(e.frames_per_bucket, 512);
    assert_eq!(e.decoded_frames, 16_777_217);
    assert_eq!(e.bins.len(), 32769);
    assert_eq!(e.bins.last().unwrap()[0].max, 2.);
    assert_eq!(e.bins.last().unwrap()[0].rms, 2.);
    assert_eq!(e.bins.last().unwrap()[1].min, -2.);
}
