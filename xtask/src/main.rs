use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let root = &xtask::sources::lexical(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/..")));
    let mut unsaid = false;
    let mut say = |text: &str| unsaid |= writeln!(std::io::stderr(), "{text}").is_err();
    let code = xtask::commands::exit(&arguments, root, &mut std::io::stdin(), &mut say);
    let silenced = unsaid && code == xtask::commands::SUCCESS;
    ExitCode::from(if silenced { xtask::commands::FAILURE } else { code })
}
