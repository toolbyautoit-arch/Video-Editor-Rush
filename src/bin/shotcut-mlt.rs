use std::{env, path::PathBuf, process::ExitCode};

const USAGE: &str = "Usage: shotcut-mlt input.json output.mlt";

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    match shotcut::mlt::export_file(&input, &output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("shotcut-mlt: {error}\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}
