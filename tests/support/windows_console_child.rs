use std::{io::Write, time::Duration};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetConsoleWindow() -> *mut std::ffi::c_void;
    fn GetConsoleCP() -> u32;
}
fn main() {
    let window = unsafe { GetConsoleWindow() } as usize;
    let cp = unsafe { GetConsoleCP() };
    let report = format!("window={window};cp={cp}");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "report") {
        println!("{report}");
        eprint!("stderr marker");
    } else if args.first().is_some_and(|arg| arg == "sleep") {
        std::fs::write(&args[1], b"ready").unwrap();
        std::thread::sleep(Duration::from_secs(30));
    } else {
        if window != 0 || cp != 0 {
            eprintln!("attached console: {report}");
            std::process::exit(23);
        }
        std::fs::write(args.last().unwrap(), report).unwrap();
        println!("frame=3");
        std::io::stdout().flush().unwrap();
        // Enough data to catch a missing concurrent stderr drain.
        std::io::stderr().write_all(&vec![b'e'; 65536]).unwrap();
    }
}
