use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let root = &xtask::sources::lexical(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/..")));
    ExitCode::from(xtask::commands::spoken(&arguments, root, &mut std::io::stdin(), &mut std::io::stderr()))
}
