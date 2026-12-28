use std::process::ExitCode;

const HELP: &str = "\
A fast, native launcher and file search for Windows 11

Usage: flitbar [OPTIONS]

Options:
  -h, --help     Print help
  -V, --version  Print version

Flitbar is in early development. There is no search window yet.";

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        None | Some("-h" | "--help") => println!("{HELP}"),
        Some("-V" | "--version") => println!("flitbar {}", env!("CARGO_PKG_VERSION")),
        Some(unknown) => {
            eprintln!("unknown option '{unknown}', try --help");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
