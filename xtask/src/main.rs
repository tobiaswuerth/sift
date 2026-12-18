use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

fn guard(root: &Path, say: &mut dyn FnMut(&str)) -> ExitCode {
    let mut call = String::new();
    if std::io::stdin().read_to_string(&mut call).is_err() {
        return ExitCode::SUCCESS;
    }
    xtask::guard::refusal(root, &call).map_or(ExitCode::SUCCESS, |reason| {
        say(&reason);
        ExitCode::from(xtask::guard::BLOCKED)
    })
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let root = &xtask::sources::lexical(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/..")));
    let mut unsaid = false;
    let mut say = |text: &str| unsaid |= writeln!(std::io::stderr(), "{text}").is_err();
    if arguments == ["guard"] {
        return guard(root, &mut say);
    }
    let green = xtask::run(&arguments, root, &xtask::steps::GATE, &mut say);
    if green && !unsaid { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
