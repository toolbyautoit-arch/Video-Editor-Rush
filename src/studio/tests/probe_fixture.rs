//! Native ffprobe stand-in used only by Studio's real-worker cancellation tests.
//! It accepts the existing probe_job arguments and never launches descendants.
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() {
    let input = PathBuf::from(std::env::args_os().last().expect("probe input argument"));
    fs::write(
        input.with_extension("started"),
        std::process::id().to_string(),
    )
    .unwrap();
    if input.file_stem().is_some_and(|s| s == "blocked") {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !input.with_extension("release").exists() {
            assert!(Instant::now() < deadline, "unreleased probe fixture");
            thread::sleep(Duration::from_millis(5));
        }
    }
    println!(
        r#"{{"streams":[{{"index":0,"codec_type":"audio","codec_name":"pcm_s16le","sample_rate":"48000","channels":2,"time_base":"1/48000","start_pts":0,"duration_ts":48000}}],"format":{{"format_name":"wav"}}}}"#
    );
}
