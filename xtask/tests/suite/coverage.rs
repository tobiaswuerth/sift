use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::tempdir;
use xtask::coverage::{
    CUT_SHORT, Lines, UNCOVERED, covered, executables, fold, folder, gaps, grouped, located, spoken,
};

use crate::{Tested, fail, heard, pass, put};

const TINY: &str = "fn main() {\n    let wanted = std::env::args().nth(1).unwrap_or_default();\n    if wanted == \"first\" {\n        println!(\"first\");\n    } else {\n        println!(\"second\");\n    }\n}\n";

fn out_folder(root: &Path) -> PathBuf {
    root.join("target").join("llvm-cov-target").join("debug").join("build").join("one").join("unit").join("out")
}

fn branch_program(root: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let source = root.join("crates").join("one").join("src").join("tiny.rs");
    fs::create_dir_all(source.parent().unwrap_or(root))?;
    fs::write(&source, TINY)?;
    let out = out_folder(root);
    fs::create_dir_all(&out)?;
    let exe = out.join(format!("tiny{}", std::env::consts::EXE_SUFFIX));
    let status = Command::new("rustc").arg("-Cinstrument-coverage").arg(&source).arg("-o").arg(&exe).status()?;
    assert!(status.success());
    Ok(exe)
}

fn injected(exe: &Path, wanted: &str, profile: &Path) -> Tested {
    let status = Command::new(exe).arg(wanted).env("LLVM_PROFILE_FILE", profile).status()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn a_line_that_ran_in_any_program_counts_as_run_and_one_in_none_is_named() -> Tested {
    let holder = tempdir()?;
    let root = holder.path();
    let exe = branch_program(root)?;
    let profiles = folder(root, None);
    injected(&exe, "first", &profiles.join("sift-first_0.profraw"))?;
    let missing = format!("crates/one/src/tiny.rs: 6: {UNCOVERED}");
    assert_eq!(heard(|say| covered(root, &profiles, &["crates/one"], say)), fail(&[missing.as_str()]));
    injected(&exe, "second", &profiles.join("sift-second_0.profraw"))?;
    assert_eq!(heard(|say| covered(root, &profiles, &["crates/one"], say)), pass(&[]));
    fs::write(out_folder(root).join("broken"), b"MZ\x90\x00")?;
    let broken = heard(|say| covered(root, &profiles, &["crates/one"], say));
    assert!(!broken.green);
    assert_eq!(broken.said.len(), 1);
    assert!(broken.said.first().is_some_and(|line| line.contains("failed:")));
    Ok(())
}

#[test]
fn a_profile_cut_short_is_named_and_left_out_while_the_whole_ones_count() -> Tested {
    let holder = tempdir()?;
    let root = holder.path();
    let exe = branch_program(root)?;
    let profiles = folder(root, None);
    let whole = profiles.join("sift-tiny_0-11.profraw");
    let cut = profiles.join("sift-tiny_0-12.profraw");
    injected(&exe, "first", &whole)?;
    injected(&exe, "second", &cut)?;
    assert_eq!(heard(|say| covered(root, &profiles, &["crates/one"], say)), pass(&[]));
    let written = fs::read(&cut)?;
    fs::write(&cut, written.get(..written.len().saturating_sub(64)).ok_or("a profile")?)?;
    let named = format!("{} {CUT_SHORT}", cut.display());
    let missing = format!("crates/one/src/tiny.rs: 6: {UNCOVERED}");
    assert_eq!(heard(|say| covered(root, &profiles, &["crates/one"], say)), fail(&[named.as_str(), missing.as_str()]));
    injected(&exe, "second", &profiles.join("sift-tiny_0-13.profraw"))?;
    assert_eq!(heard(|say| covered(root, &profiles, &["crates/one"], say)), pass(&[named.as_str()]));
    Ok(())
}

#[test]
fn more_profiles_than_a_command_line_holds_are_merged() -> Tested {
    let holder = tempdir()?;
    let root = holder.path();
    let exe = branch_program(root)?;
    let profiles = folder(root, None);
    let first = profiles.join("sift-tiny_0-1.profraw");
    injected(&exe, "first", &first)?;
    injected(&exe, "second", &profiles.join("sift-tiny_0-2.profraw"))?;
    let longest = 32_767_usize;
    let each = first.display().to_string().len();
    for number in 3..longest.div_ceil(each).saturating_add(4) {
        fs::copy(&first, profiles.join(format!("sift-tiny_0-{number}.profraw")))?;
    }
    assert_eq!(heard(|say| covered(root, &profiles, &["crates/one"], say)), pass(&[]));
    Ok(())
}

#[test]
fn lcov_lines_are_kept_for_measured_files_only_and_any_program_covers_them() {
    let mut lines = Lines::new();
    let text = "SF:/work/crates/one/src/a.rs\nDA:3,1\nDA:4,0\nDA:5,7,checksum\nDA:,1\nDA:6\nDA:7,x\nend_of_record\nSF:/work/crates/one/tests/suite/a.rs\nDA:1,0\nend_of_record\nSF:/work/crates/one/src/x_tests.rs\nDA:1,0\nend_of_record\nSF:/work/crates/one/src/tests.rs\nDA:1,0\nend_of_record\nSF:/work/crates/two/src/c.rs\nDA:1,0\nend_of_record\nSF:/work/target/gen.rs\nDA:1,0\nend_of_record\nSF:/work\nDA:1,0\nend_of_record\nSF:/elsewhere/x.rs\nDA:1,0\nend_of_record\nSF:/work/crates/one/src/b.rs\nDA:9,0\nend_of_record\n";
    fold(&mut lines, text, Path::new("/work"), &["crates/one"]);
    let later =
        "SF:/work/crates/one/src/a.rs\nDA:3,0\nend_of_record\nSF:/work/crates/one/src/b.rs\nDA:9,2\nend_of_record\n";
    fold(&mut lines, later, Path::new("/work"), &["crates/one"]);
    let mut wanted = Lines::new();
    wanted.insert("crates/one/src/a.rs".to_owned(), BTreeMap::from([(3, true), (4, false), (5, true)]));
    wanted.insert("crates/one/src/b.rs".to_owned(), BTreeMap::from([(9, true)]));
    assert_eq!(lines, wanted);
    let mut whole = Lines::new();
    fold(&mut whole, "SF:/work/crates/two/src/c.rs\nDA:1,0\nend_of_record\n", Path::new("/work"), &[]);
    assert_eq!(whole, Lines::from([("crates/two/src/c.rs".to_owned(), BTreeMap::from([(1, false)]))]));
}

#[test]
fn a_count_below_zero_that_the_profile_wrapped_is_no_proof_that_a_line_ran() {
    let mut lines = Lines::new();
    let text = "SF:/work/crates/one/src/a.rs\nDA:3,18446744073709551615\nDA:4,9223372036854775808\nDA:5,9223372036854775807\nend_of_record\n";
    fold(&mut lines, text, Path::new("/work"), &[]);
    let wanted = Lines::from([("crates/one/src/a.rs".to_owned(), BTreeMap::from([(3, false), (4, false), (5, true)]))]);
    assert_eq!(lines, wanted);
    let proven = "SF:/work/crates/one/src/a.rs\nDA:3,1\nDA:5,18446744073709551615\nend_of_record\n";
    fold(&mut lines, proven, Path::new("/work"), &[]);
    let later = Lines::from([("crates/one/src/a.rs".to_owned(), BTreeMap::from([(3, true), (4, false), (5, true)]))]);
    assert_eq!(lines, later);
}

#[test]
fn missing_lines_are_named_compressed_in_ranges() {
    let mut lines = Lines::new();
    let first = BTreeMap::from([
        (2, true),
        (3, false),
        (4, false),
        (5, false),
        (7, true),
        (9, false),
        (11, false),
        (12, false),
    ]);
    lines.insert("crates/one/src/a.rs".to_owned(), first);
    lines.insert("crates/one/src/b.rs".to_owned(), BTreeMap::from([(1, true)]));
    let wanted = format!("crates/one/src/a.rs: 3-5, 9, 11-12: {UNCOVERED}");
    assert_eq!(gaps(&lines), [wanted]);
}

#[test]
fn profiles_are_grouped_by_the_program_that_wrote_them() -> Tested {
    let holder = tempdir()?;
    let root = holder.path();
    for name in [
        "sift-aa_0.profraw",
        "sift-aa_1.profraw",
        "sift-bb.profraw",
        "sift-.profraw",
        "other-aa.profraw",
        "sift-aa.txt",
        "sift-aa_0.profraw.bak",
    ] {
        put(root, name, "x")?;
    }
    let groups = grouped(root)?;
    let keys: Vec<&str> = groups.keys().map(String::as_str).collect();
    assert_eq!(keys, ["aa", "bb"]);
    assert_eq!(groups.get("aa").map(Vec::len), Some(2));
    assert_eq!(groups.get("bb").map(Vec::len), Some(1));
    assert_eq!(grouped(&root.join("absent"))?, BTreeMap::new());
    let refused = grouped(&root.join("sift-aa_0.profraw")).err().map(|error| error.kind());
    assert_eq!(refused, Some(io::ErrorKind::NotADirectory));
    Ok(())
}

#[test]
fn programs_are_found_by_their_magic_bytes_under_the_build_folder() -> Tested {
    let holder = tempdir()?;
    let root = holder.path();
    let out = out_folder(root);
    fs::create_dir_all(&out)?;
    fs::write(out.join("pe"), b"MZ\x90\x00")?;
    fs::write(out.join("elf"), b"\x7fELF\x02\x01")?;
    fs::write(out.join("build_script_build"), b"MZ\x90\x00")?;
    fs::write(out.join("notes.txt"), b"hello there")?;
    fs::write(out.join("short"), b"X")?;
    fs::create_dir(out.join("nested"))?;
    let found = executables(&root.join("target").join("llvm-cov-target"))?;
    let names: Vec<String> =
        found.iter().map(|path| path.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["elf", "pe"]);
    assert_eq!(executables(root)?, Vec::<PathBuf>::new());
    let broken = tempdir()?;
    put(broken.path(), "debug/build", "not a folder")?;
    let refused = executables(broken.path()).err().map(|error| error.kind());
    assert_eq!(refused, Some(io::ErrorKind::NotADirectory));
    Ok(())
}

#[test]
fn the_profile_folder_follows_the_target_directory_of_the_call() -> Tested {
    let absolute = tempdir()?;
    let root = Path::new("/work");
    assert_eq!(folder(root, None), PathBuf::from("/work/target/llvm-cov-target"));
    assert_eq!(folder(root, Some(OsStr::new("elsewhere"))), PathBuf::from("/work/elsewhere/llvm-cov-target"));
    assert_eq!(folder(root, Some(absolute.path().as_os_str())), absolute.path().join("llvm-cov-target"));
    Ok(())
}

#[test]
fn the_llvm_tools_are_found_in_the_toolchains_sysroot_and_told_when_absent() -> Tested {
    let holder = tempdir()?;
    let root = holder.path();
    let silent = heard(|say| located(None, None, say).is_some());
    assert!(!silent.green);
    assert_eq!(silent.said.len(), 1);
    assert!(silent.said.first().is_some_and(|line| line.starts_with("rustc did not say")));
    let sysroot = root.to_string_lossy().into_owned();
    let missing = heard(|say| located(Some(&sysroot), Some("no-host"), say).is_some());
    assert!(!missing.green);
    assert!(missing.said.first().is_some_and(|line| line.starts_with("llvm-cov and llvm-profdata are not in")));
    let bin = root.join("lib").join("rustlib").join("host").join("bin");
    fs::create_dir_all(&bin)?;
    let suffix = std::env::consts::EXE_SUFFIX;
    fs::write(bin.join(format!("llvm-cov{suffix}")), "")?;
    fs::write(bin.join(format!("llvm-profdata{suffix}")), "")?;
    let found = heard(|say| located(Some(&sysroot), Some(" host "), say).is_some());
    assert_eq!(found, pass(&[]));
    Ok(())
}

#[test]
fn a_spoken_command_gives_its_output_or_says_it_did_not_start_or_failed() {
    let mut version = Command::new("cargo");
    version.arg("--version");
    let said = spoken("cargo", &mut version).unwrap_or_else(|error| error.to_string());
    assert!(said.starts_with("cargo "));
    let mut unknown = Command::new("cargo");
    unknown.arg("no-such-subcommand-for-the-gate");
    let failed = match spoken("cargo", &mut unknown) {
        Ok(text) => text,
        Err(error) => error.to_string(),
    };
    assert!(failed.starts_with("cargo failed:"));
    let mut absent = Command::new("no-such-program-for-the-gate");
    absent.arg("--version");
    let missing = match spoken("no-such-program-for-the-gate", &mut absent) {
        Ok(text) => text,
        Err(error) => error.to_string(),
    };
    assert!(missing.starts_with("no-such-program-for-the-gate did not start:"));
}

#[test]
fn a_run_that_cannot_be_measured_says_why() -> Tested {
    let absent = tempdir()?;
    let nowhere = folder(absent.path(), None);
    let none = format!("the tests wrote no profile under {}: there is nothing to measure", nowhere.display());
    assert_eq!(heard(|say| covered(absent.path(), &nowhere, &[], say)), fail(&[none.as_str()]));
    let empty = tempdir()?;
    let folder_empty = folder(empty.path(), None);
    fs::create_dir_all(&folder_empty)?;
    put(&folder_empty, "sift-aa_0.profraw", "not a profile")?;
    let bare = format!("no program lies under {} to read the profiles against", folder_empty.display());
    assert_eq!(heard(|say| covered(empty.path(), &folder_empty, &[], say)), fail(&[bare.as_str()]));
    let out = folder_empty.join("debug").join("build").join("one").join("unit").join("out");
    fs::create_dir_all(&out)?;
    fs::write(out.join("pe"), b"MZ\x90\x00")?;
    let broken = heard(|say| covered(empty.path(), &folder_empty, &[], say));
    assert!(!broken.green);
    assert!(broken.said.first().is_some_and(|line| line.contains("failed:")));
    let blocked = tempdir()?;
    let folder_blocked = folder(blocked.path(), None);
    fs::create_dir_all(&folder_blocked)?;
    put(&folder_blocked, "sift-aa_0.profraw", "not a profile")?;
    let blocked_out = folder_blocked.join("debug").join("build").join("one").join("unit").join("out");
    fs::create_dir_all(&blocked_out)?;
    fs::write(blocked_out.join("pe"), b"MZ\x90\x00")?;
    put(&folder_blocked, "splits", "a file where the folder should be")?;
    let made = format!("{} cannot be made:", folder_blocked.join("splits").display());
    let unwritable = heard(|say| covered(blocked.path(), &folder_blocked, &[], say));
    assert!(!unwritable.green);
    assert!(unwritable.said.first().is_some_and(|line| line.starts_with(&made)));
    let as_file = tempdir()?;
    put(as_file.path(), "target/llvm-cov-target", "a file where the folder should be")?;
    let file = folder(as_file.path(), None);
    let unlisted = heard(|say| covered(as_file.path(), &file, &[], say));
    assert!(!unlisted.green);
    assert!(unlisted.said.first().is_some_and(|line| line.starts_with("the profiles under ")));
    let bad_objects = tempdir()?;
    let bad_folder = folder(bad_objects.path(), None);
    fs::create_dir_all(&bad_folder)?;
    put(&bad_folder, "sift-aa_0.profraw", "not a profile")?;
    put(&bad_folder, "debug/build", "a file where the folder should be")?;
    let programs = heard(|say| covered(bad_objects.path(), &bad_folder, &[], say));
    assert!(!programs.green);
    assert!(programs.said.first().is_some_and(|line| line.starts_with("the programs under ")));
    Ok(())
}
