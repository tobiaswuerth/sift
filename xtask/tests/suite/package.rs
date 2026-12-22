use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::{TempDir, tempdir};
use xtask::package::{Parcel, Site, faults, packed, written};
use xtask::processes::Run;
use xtask::tools;

use crate::{Tested, fail, failure, heard, pass, put};

pub(crate) const VERSION: &[Run] = &[Run::plain("cargo", &["--version"])];
pub(crate) const SECOND_FAILS: &[Run] =
    &[Run::plain("cargo", &["--version"]), Run::plain("cargo", &["no-such-subcommand-for-the-gate"])];
const METADATA: Run = Run::plain("cargo", &["metadata", "--format-version", "1", "--offline"]);
const PROGRAMS: &[&str] = &["sift", "sift-model", "sift-convert"];
const NOTICES: &str = "sift is built from the crates and libraries named below. Each stands with its version, the \
                       licence it declares, and the licence texts and notices its package holds.\n\
                       \n======== sift ========\n\n-------- LICENSE --------\n\nsift terms\n\
                       \n======== PDFium chromium/8179 ========\n\n-------- LICENSE --------\n\npdf terms\n\
                       \n-------- freetype.txt --------\n\nfreetype terms\n\
                       \n-------- zlib.txt --------\n\nzlib terms\n\
                       \n======== lantern 1.0.0 (MIT) ========\n\n-------- LICENSE --------\n\nlantern terms\n";
const NOT_FOUND: &str = "entity not found";
const NO_SURVEY: &str = "the crates of the package could not be listed";
const NO_PDF_LICENCE: &str = "the PDF library's LICENSE and its folder licenses lie neither beside it nor one folder \
                              above: unpack the archive of pdfium-binaries as it is, with both";
const OTHER_LIBRARY: &str = "is not the PDF library the gate is pinned to: the package step copies the pinned one";

pub(crate) const fn parcel(installs: &'static [Run]) -> Parcel {
    Parcel {
        installs,
        survey: METADATA,
        folder: "target/package",
        programs: PROGRAMS,
        crates: &["harbor"],
        compiler: "rustc",
    }
}

const fn surveying(survey: Run) -> Parcel {
    Parcel { survey, ..parcel(VERSION) }
}

fn manifest(name: &str, rest: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n{rest}")
}

pub(crate) struct Workshop {
    held: TempDir,
}

impl Workshop {
    pub(crate) fn new() -> io::Result<Self> {
        let held = tempdir()?;
        let needs = "[dependencies]\nlantern = { path = \"../lantern\" }\n\
                     [target.'cfg(target_os = \"none\")'.dependencies]\nghost = { path = \"../ghost\" }\n\
                     [workspace]\n";
        put(held.path(), "app/Cargo.toml", &manifest("harbor", needs))?;
        put(held.path(), "app/LICENSE", "sift terms\n")?;
        for name in ["app", "lantern", "ghost"] {
            put(held.path(), &format!("{name}/src/lib.rs"), "")?;
        }
        for name in ["lantern", "ghost"] {
            put(held.path(), &format!("{name}/Cargo.toml"), &manifest(name, ""))?;
            put(held.path(), &format!("{name}/LICENSE"), &format!("{name} terms\n"))?;
        }
        put(held.path(), "pdf/LICENSE", "pdf terms\n")?;
        put(held.path(), "pdf/licenses/zlib.txt", "zlib terms\n")?;
        put(held.path(), "pdf/licenses/freetype.txt", "freetype terms\n")?;
        put(held.path(), "pdf/licenses/deeper/inner.txt", "no file of the folder itself\n")?;
        put(held.path(), "pdf/bin/library", "any bytes")?;
        Ok(Self { held })
    }

    pub(crate) fn root(&self) -> PathBuf {
        self.held.path().join("app")
    }

    fn library(&self) -> PathBuf {
        self.held.path().join("pdf/bin/library")
    }

    fn pinned(&self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let real = std::env::var_os(tools::PDF.variable).ok_or("PDFIUM_DYLIB_PATH names the PDF library")?;
        fs::copy(real, self.library())?;
        Ok(self.library())
    }
}

fn noticed() -> Result<String, Box<dyn std::error::Error>> {
    let rustc = || xtask::children::program("rustc");
    let standard = xtask::package::standard(&mut rustc(), &mut rustc())?;
    let text = fs::read_to_string(&standard.notice)?.replace("\r\n", "\n");
    let section = format!(
        "\n======== the Rust standard library {} ========\n\n-------- COPYRIGHT-library.html --------\n\n{}\n",
        standard.release,
        text.trim_end()
    );
    let (before, crates) = NOTICES.split_once("\n======== lantern").ok_or("the notices name the crate")?;
    Ok(format!("{before}{section}\n======== lantern{crates}"))
}

fn library_name() -> String {
    format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}")
}

fn folder(root: &Path) -> PathBuf {
    root.join("target/package")
}

fn program(root: &Path, name: &str) -> PathBuf {
    folder(root).join("bin").join(format!("{name}{EXE_SUFFIX}"))
}

fn lacking(root: &Path, name: &str) -> String {
    format!("the package lacks the program {}: the package step installs it", program(root, name).display())
}

fn installed(root: &Path) -> io::Result<()> {
    fs::create_dir_all(folder(root).join("bin"))?;
    PROGRAMS.iter().try_for_each(|name| fs::write(program(root, name), ""))
}

#[test]
fn the_notices_of_the_package_hold_the_library_licence_and_the_crates_built_for_this_host() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.library());
    let site = Site { root: &root, library: Some(&library) };
    assert_eq!(written(&parcel(VERSION), &site, &library), Ok(noticed()?));
    assert!(noticed()?.contains("Copyright notices for The Rust Standard Library"));
    let absent = Parcel { compiler: "no-such-program-for-the-gate", ..parcel(VERSION) };
    let why = failure(std::process::Command::new(absent.compiler).status());
    let unnoticed = "the notice of the Rust standard library, which every program holds, could not be found";
    assert_eq!(written(&absent, &site, &library), Err(vec![format!("{unnoticed}: rustc did not start: {why}")]));
    Ok(())
}

#[test]
fn the_pdf_licences_are_taken_beside_the_library_before_one_folder_above_and_nowhere_else() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.library());
    let site = Site { root: &root, library: Some(&library) };
    let beside = library.with_file_name("LICENSE");
    fs::write(&beside, "nearer terms\n")?;
    let unlisted = failure(fs::read_dir(library.with_file_name("licenses")));
    assert_eq!(written(&parcel(VERSION), &site, &library), Err(vec![format!("{NO_PDF_LICENCE} ({unlisted})")]));
    put(&library.with_file_name("licenses"), "only.txt", "only terms\n")?;
    let nearer = noticed()?
        .replace("pdf terms", "nearer terms")
        .replace("\n-------- freetype.txt --------\n\nfreetype terms\n", "\n-------- only.txt --------\n\nonly terms\n")
        .replace("\n-------- zlib.txt --------\n\nzlib terms\n", "");
    assert_eq!(written(&parcel(VERSION), &site, &library), Ok(nearer.clone()));
    let above = library.with_file_name("deeper").join("library");
    assert_eq!(written(&parcel(VERSION), &site, &above), Ok(nearer));
    let deeper = library.with_file_name("deeper").join("still").join("library");
    assert_eq!(written(&parcel(VERSION), &site, &deeper), Err(vec![format!("{NO_PDF_LICENCE} ({NOT_FOUND})")]));
    Ok(())
}

#[test]
fn a_licence_folder_that_holds_no_file_is_a_fault() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.library());
    let site = Site { root: &root, library: Some(&library) };
    let folder = library.with_file_name("licenses");
    fs::write(library.with_file_name("LICENSE"), "nearer terms\n")?;
    fs::create_dir_all(folder.join("inner"))?;
    assert_eq!(written(&parcel(VERSION), &site, &library), Err(vec![format!("{NO_PDF_LICENCE} ({NOT_FOUND})")]));
    Ok(())
}

#[test]
fn an_unnamed_library_is_the_fault_of_an_unset_variable() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    let site = Site { root: &root, library: None };
    let unset = format!("PDFIUM_DYLIB_PATH is not set: {}", tools::PDF.install);
    assert_eq!(heard(|say| packed(&parcel(VERSION), &site, say)), fail(&[unset.as_str()]));
    assert!(!folder(&root).exists());
    Ok(())
}

#[test]
fn a_survey_that_does_not_start_or_answers_no_json_is_a_fault_with_its_reason() -> Tested {
    const ABSENT: Run = Run::plain("no-such-program-for-the-gate", &[]);
    const CHATTY: Run = Run::plain("git", &["-c", "alias.say=!f(){ echo 'not json'; };f", "say"]);
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.library());
    let site = Site { root: &root, library: Some(&library) };
    let why = failure(std::process::Command::new(ABSENT.program).status());
    let unstarted = format!("{NO_SURVEY}: no-such-program-for-the-gate did not start: {why}");
    assert_eq!(written(&surveying(ABSENT), &site, &library), Err(vec![unstarted]));
    let unread = serde_json::from_str::<Value>("not json\n").err().ok_or("the words are no JSON")?;
    let answered = format!("{NO_SURVEY}: {unread}");
    assert_eq!(written(&surveying(CHATTY), &site, &library), Err(vec![answered]));
    Ok(())
}

#[test]
fn a_library_without_its_licences_fails_the_step_before_anything_is_put_into_the_package() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    let bare = shop.library().with_file_name("deeper").join("still").join("library");
    let site = Site { root: &root, library: Some(&bare) };
    let unlicensed = format!("{NO_PDF_LICENCE} ({NOT_FOUND})");
    assert_eq!(heard(|say| packed(&parcel(VERSION), &site, say)), fail(&[unlicensed.as_str()]));
    assert!(!folder(&root).exists());
    Ok(())
}

#[test]
fn an_install_that_fails_stops_the_step_before_anything_is_put_into_the_package() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.library());
    let site = Site { root: &root, library: Some(&library) };
    assert_eq!(heard(|say| packed(&parcel(SECOND_FAILS), &site, say)), fail(&[]));
    assert!(!folder(&root).exists());
    Ok(())
}

#[test]
fn the_step_puts_library_and_notices_beside_the_programs_and_fails_only_for_programs_not_installed() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.pinned()?);
    let site = Site { root: &root, library: Some(&library) };
    let lacks = [lacking(&root, "sift"), lacking(&root, "sift-model"), lacking(&root, "sift-convert")];
    let lacks: Vec<&str> = lacks.iter().map(String::as_str).collect();
    assert_eq!(heard(|say| packed(&parcel(VERSION), &site, say)), fail(&lacks));
    assert_eq!(fs::read(folder(&root).join("bin").join(library_name()))?, fs::read(&library)?);
    assert_eq!(fs::read_to_string(folder(&root).join("NOTICES.txt"))?, noticed()?);
    installed(&root)?;
    assert_eq!(heard(|say| packed(&parcel(VERSION), &site, say)), pass(&[]));
    Ok(())
}

fn assert_blocked(shop: &Workshop, what: &str, why: io::Result<u64>) {
    let (root, library) = (shop.root(), shop.library());
    let site = Site { root: &root, library: Some(&library) };
    let said = format!("{what} could not be put into the package: {}", failure(why));
    assert_eq!(heard(|say| packed(&parcel(VERSION), &site, say)), fail(&[said.as_str()]));
}

#[test]
fn a_package_folder_that_cannot_be_made_is_a_fault() -> Tested {
    let shop = Workshop::new()?;
    put(&shop.root(), "target", "a file where the folder should be")?;
    let why = fs::create_dir_all(folder(&shop.root()).join("bin")).map(|()| 0);
    assert_blocked(&shop, "bin", why);
    Ok(())
}

#[test]
fn a_library_that_cannot_be_copied_is_a_fault() -> Tested {
    let shop = Workshop::new()?;
    let target = folder(&shop.root()).join("bin").join(library_name());
    fs::create_dir_all(&target)?;
    let why = fs::write(&target, "").map(|()| 0);
    assert_blocked(&shop, &library_name(), why);
    Ok(())
}

#[test]
fn notices_that_cannot_be_written_are_a_fault() -> Tested {
    let shop = Workshop::new()?;
    let target = folder(&shop.root()).join("NOTICES.txt");
    fs::create_dir_all(&target)?;
    let why = fs::write(&target, "").map(|()| 0);
    assert_blocked(&shop, "NOTICES.txt", why);
    Ok(())
}

#[test]
fn a_sound_package_has_no_fault_and_notices_edited_or_missing_are_named() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.pinned()?);
    let site = Site { root: &root, library: Some(&library) };
    installed(&root)?;
    fs::copy(&library, folder(&root).join("bin").join(library_name()))?;
    let notices = folder(&root).join("NOTICES.txt");
    fs::write(&notices, "the text")?;
    assert_eq!(faults(&parcel(VERSION), &site, "the text"), Vec::<String>::new());
    let edited =
        format!("{} is not what the package step writes: it is generated, never edited by hand", notices.display());
    assert_eq!(faults(&parcel(VERSION), &site, "another text"), [edited]);
    fs::remove_file(&notices)?;
    let why = failure(fs::read_to_string(&notices));
    let missing = format!("{} cannot be read ({why}): the package step writes it", notices.display());
    assert_eq!(faults(&parcel(VERSION), &site, "the text"), [missing]);
    Ok(())
}

#[test]
fn a_missing_program_and_a_library_that_is_absent_or_not_the_pinned_one_are_named() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    let site = Site { root: &root, library: None };
    installed(&root)?;
    fs::remove_file(program(&root, "sift-model"))?;
    fs::create_dir(program(&root, "sift-model"))?;
    let placed = folder(&root).join("bin").join(library_name());
    fs::write(folder(&root).join("NOTICES.txt"), "the text")?;
    let why = failure(fs::read(&placed));
    let absent = format!("{} cannot be read ({why}): the package step copies it", placed.display());
    assert_eq!(faults(&parcel(VERSION), &site, "the text"), [lacking(&root, "sift-model"), absent]);
    fs::write(&placed, "another library")?;
    let other = format!("{} {OTHER_LIBRARY}", placed.display());
    assert_eq!(faults(&parcel(VERSION), &site, "the text"), [lacking(&root, "sift-model"), other]);
    Ok(())
}
