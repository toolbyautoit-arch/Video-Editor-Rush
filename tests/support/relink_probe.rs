//! Std-only ffprobe/harmless ffmpeg stand-in for the external relink contracts.
//! JSON is probe data only; preview returns a synthetic black RGBA frame.
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.iter().any(|a| a == "-show_streams") {
        if args.iter().any(|a| a == "rawvideo") {
            // All contract projects have the same explicit 1280x720 profile.
            io::stdout().write_all(&vec![0; 1280 * 720 * 4]).unwrap();
        }
        return;
    }
    let input = PathBuf::from(args.last().expect("probe input"));
    fs::write(
        input.with_extension("started"),
        std::process::id().to_string(),
    )
    .unwrap();
    if input.with_extension("block").exists() {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !input.with_extension("release").exists() {
            assert!(Instant::now() < deadline, "unreleased relink probe");
            thread::sleep(Duration::from_millis(5));
        }
    }
    if input.with_extension("fail").exists() {
        eprintln!("intentional probe failure");
        std::process::exit(9);
    }
    let json = fs::read(input.with_extension("json")).expect("probe JSON sidecar");
    io::stdout().write_all(&json).unwrap();
}
