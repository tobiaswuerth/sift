use std::path::Path;
use std::process::Output;

use sift_testkit::golden::assert_golden;

use crate::rig::{Tested, command, refused};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const COMMANDS: [&str; 18] = [
    "setup",
    "add",
    "remove",
    "move",
    "model",
    "ranker",
    "door",
    "collections",
    "sync",
    "search",
    "read",
    "status",
    "serve",
    "stop",
    "agent",
    "mcp",
    "token",
    "config",
];

fn printed(output: &Output) -> String {
    let program = format!("sift{}", std::env::consts::EXE_SUFFIX);
    String::from_utf8_lossy(&output.stdout).replace(&program, "sift")
}

#[test]
fn every_command_describes_itself_with_the_text_on_record() -> Tested {
    let folder = Path::new(CRATE);
    assert_golden(folder, "help-sift.txt", &printed(&command(None, &["--help"]).output()?));
    for name in COMMANDS {
        let output = command(None, &[name, "--help"]).output()?;
        assert_golden(folder, &format!("help-{name}.txt"), &printed(&output));
    }
    Ok(())
}

#[test]
fn the_version_is_the_packages() -> Tested {
    let shown = printed(&command(None, &["--version"]).output()?);
    assert_eq!(shown, format!("sift {}\n", env!("CARGO_PKG_VERSION")));
    Ok(())
}

#[test]
fn a_command_that_does_not_exist_is_refused_with_the_exit_code_two() -> Tested {
    let (code, said) = refused(&command(None, &["frobnicate"]).output()?);
    assert_eq!(code, Some(2));
    assert!(said.contains("unrecognized subcommand 'frobnicate'"), "{said}");
    Ok(())
}
