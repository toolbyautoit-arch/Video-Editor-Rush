use shotcut::{
    analysis::{AnalysisError, Submit, WaveformHandle, WaveformTicket},
    domain::{Frame, Rate},
    media::Toolchain,
    timeline::Asset,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
fn asset() -> Asset {
    Asset {
        path: PathBuf::from("absent.wav"),
        duration: Frame(1),
        duration_rate: Rate { num: 48000, den: 1 },
        audio: None,
        video: None,
        still_image: false,
    }
}
#[test]
fn worker_retains_ticket_and_rejects_old_epoch_without_blocking_drop() {
    let h = WaveformHandle::start(Toolchain {
        ffmpeg: "absent.exe".into(),
        ffprobe: "absent.exe".into(),
    })
    .unwrap();
    h.invalidate(7);
    let t = WaveformTicket {
        epoch: 7,
        request: 2,
    };
    assert_eq!(
        h.request(
            WaveformTicket {
                epoch: 6,
                request: 1
            },
            asset(),
            PathBuf::from(".")
        ),
        Submit::Closed
    );
    assert_eq!(h.request(t, asset(), PathBuf::from(".")), Submit::Queued);
    let start = Instant::now();
    let reply = loop {
        if let Some(r) = h.poll() {
            break r;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(reply.ticket, t);
    assert!(matches!(reply.result, Err(AnalysisError::Invalid(_))));
    assert!(h.poll().is_none());
    let start = Instant::now();
    drop(h);
    assert!(start.elapsed() < Duration::from_millis(100));
}
#[test]
fn burst_replaces_pending_and_invalidated_epoch_cannot_publish() {
    let h = WaveformHandle::start(Toolchain {
        ffmpeg: "absent.exe".into(),
        ffprobe: "absent.exe".into(),
    })
    .unwrap();
    h.invalidate(20);
    for request in 0..1000 {
        let _ = h.request(
            WaveformTicket { epoch: 20, request },
            asset(),
            PathBuf::from("."),
        );
    }
    h.invalidate(21);
    let latest = WaveformTicket {
        epoch: 21,
        request: 1001,
    };
    let _ = h.request(latest, asset(), PathBuf::from("."));
    let start = Instant::now();
    let reply = loop {
        if let Some(r) = h.poll() {
            break r;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::yield_now();
    };
    assert_eq!(reply.ticket, latest);
    assert!(h.poll().is_none());
}
