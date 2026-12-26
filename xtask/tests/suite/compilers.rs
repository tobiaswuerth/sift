use std::path::Path;

use xtask::compilers::{NO_ASSEMBLER, assembler, c_compiler, located, locator, version};

use crate::parcel::scripted;
use crate::{Tested, failure};

#[test]
fn the_newest_compiler_that_visual_studio_names_is_taken() -> Tested {
    let two = "printf 'one\\\\cl.exe\\r\\ntwo\\\\cl.exe\\r\\n\\r\\n'";
    assert_eq!(located(&mut scripted(two))?, "two\\cl.exe");
    assert_eq!(failure(located(&mut scripted("true"))), "Visual Studio names no C compiler");
    Ok(())
}

#[test]
fn visual_studio_is_asked_where_its_installer_always_lies() {
    let asked = locator(Some("/fictional/programs".into()));
    let place = Path::new("/fictional/programs").join("Microsoft Visual Studio/Installer/vswhere.exe");
    assert_eq!(asked.get_program(), place);
    let words: Vec<_> = asked.get_args().map(|word| word.to_string_lossy().into_owned()).collect();
    assert_eq!(words, ["-latest", "-products", "*", "-find", "VC\\Tools\\MSVC\\**\\bin\\Hostx64\\x64\\cl.exe"]);
    assert_eq!(locator(None).get_program(), "Microsoft Visual Studio/Installer/vswhere.exe");
}

#[test]
fn a_compiler_is_named_by_the_first_line_it_says_wherever_it_says_it() -> Tested {
    let banner = "echo 'usage: example'; echo >&2; echo 'Example C Compiler 1.2.3 ' >&2; echo 'of Harbor' >&2";
    assert_eq!(version(&mut scripted(banner))?, "Example C Compiler 1.2.3");
    assert_eq!(version(&mut scripted("echo 'cc (Example) 1.2.3'"))?, "cc (Example) 1.2.3");
    assert_eq!(failure(version(&mut scripted("true"))), "the C compiler does not say its version");
    Ok(())
}

#[test]
fn the_c_compiler_of_this_machine_says_its_name_and_version() -> Tested {
    let said = c_compiler()?;
    let named = if cfg!(windows) { said.contains("C/C++") } else { said.starts_with("cc ") || said.contains("clang") };
    assert!(named && said.chars().any(|letter| letter.is_ascii_digit()), "{said}");
    assert_eq!(said.contains("; "), cfg!(windows), "{said}");
    Ok(())
}

#[test]
fn the_assembler_is_named_by_what_it_says_and_its_absence_is_said_too() {
    assert_eq!(assembler(&mut scripted("echo 'NASM version 2.16.03'")), "NASM version 2.16.03");
    assert_eq!(assembler(&mut std::process::Command::new("no-such-assembler-for-the-gate")), NO_ASSEMBLER);
}
