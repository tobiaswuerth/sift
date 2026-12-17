use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new("."));
    let mut say = |text: &str| {
        writeln!(std::io::stderr(), "{text}").ok();
    };
    if xtask::run(&arguments, root, xtask::steps::STEPS, &mut say) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
