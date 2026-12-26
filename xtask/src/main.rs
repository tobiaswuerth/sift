use std::path::Path;
use std::process::ExitCode;

use xtask::commands::{Outputs, Start, started};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let built = xtask::sources::lexical(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/..")));
    let stand = std::env::current_dir().unwrap_or_default();
    let start = Start { stand: &stand, built: &built };
    let mut outputs = Outputs { said: &mut std::io::stderr(), answered: &mut std::io::stdout() };
    ExitCode::from(started(&arguments, &start, &mut std::io::stdin(), &mut outputs))
}
