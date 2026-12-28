use std::process::{Command, Output};

use sift_testkit::homes;

use crate::Tested;

fn fetching(arguments: &[&str]) -> Result<Output, std::io::Error> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    homes::sealed(&mut command).arg("fetch").args(arguments).output()
}

#[test]
fn a_name_that_sift_does_not_provide_is_refused_and_nothing_is_written() -> Tested {
    let folder = tempfile::tempdir()?;
    let to = folder.path().join("fetched");
    let output = fetching(&["no-such-package", "--to", &to.to_string_lossy()])?;
    assert_eq!(
        (output.status.code(), String::from_utf8_lossy(&output.stderr).trim(), output.stdout.as_slice()),
        (
            Some(1),
            "sift-model: sift provides no embedding package named `no-such-package`: the embedding package is \
             `voyage-4-nano`",
            b"".as_slice()
        )
    );
    assert!(!to.try_exists()?);
    Ok(())
}

#[test]
fn the_fetch_command_describes_its_name_and_its_folder() -> Tested {
    let output = fetching(&["--help"])?;
    let program = format!("sift-model{}", std::env::consts::EXE_SUFFIX);
    let shown = String::from_utf8_lossy(&output.stdout).replace(&program, "sift-model");
    assert_eq!(
        shown,
        "Fetch a provided package by its name\n\n\
         Usage: sift-model fetch [OPTIONS] --to <TO> <NAME>\n\n\
         Arguments:\n  <NAME>  The name of the package\n\n\
         Options:\n      \
         --to <TO>                The folder to put the package into, under its hash\n      \
         --libraries <LIBRARIES>  The folder of the libraries the models run on, which must be on the system's search \
         path for libraries\n      \
         --runtime <RUNTIME>      The folder holding ONNX Runtime (default: the program's own folder)\n  \
         -h, --help                   Print help\n"
    );
    Ok(())
}

#[test]
fn a_fetch_without_a_folder_to_put_into_is_refused_by_the_arguments() -> Tested {
    let output = fetching(&["no-such-package"])?;
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!((output.status.code(), said.contains("--to <TO>")), (Some(2), true), "{said}");
    Ok(())
}
