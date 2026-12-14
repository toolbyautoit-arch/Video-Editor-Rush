//! Std-only ffprobe stand-in for independent missing-search worker contracts.
//! JSON is parser input only; no decoded-media or preview-quality claim is made.
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn append(path: PathBuf, value: &str) {
    use std::fs::OpenOptions;
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(f, "{value}").unwrap();
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.iter().any(|a| a == "-show_streams") {
        return;
    }
    let input = PathBuf::from(args.last().expect("probe input"));
    append(
        input.with_extension("started"),
        &std::process::id().to_string(),
    );
    let invocation_path = input.with_extension("invocations");
    let invocations = fs::read_to_string(&invocation_path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
        + 1;
    fs::write(invocation_path, invocations.to_string()).unwrap();

    if input.with_extension("block").exists() {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !input.with_extension("release").exists() {
            assert!(Instant::now() < deadline, "unreleased missing-search probe");
            thread::sleep(Duration::from_millis(5));
        }
    }
    if input.with_extension("fail").exists() {
        eprintln!("intentional missing-search probe failure");
        append(input.with_extension("failed"), "9");
        append(input.with_extension("exits"), "9");
        std::process::exit(9);
    }
    let json = fs::read(input.with_extension("json")).expect("probe JSON sidecar");
    io::stdout().write_all(&json).unwrap();
    append(input.with_extension("exits"), "0");
}
