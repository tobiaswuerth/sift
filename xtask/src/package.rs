use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::iter;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::children::{self, BUILD_FOLDER, FLAGS_VARIABLE};
use crate::coverage::spoken;
use crate::files::walked;
use crate::leaks::{self, Unwelcome};
use crate::notices::{Beside, Latin, NOTICES_FILE, OWN_LICENCE, notices, shipped};
use crate::private::PUBLIC;
use crate::processes::{Run, cleared, command, ran, told};
use crate::records;
use crate::seal::{files_print, hashed};
use crate::tools::{self, PDF_VERSION};
use crate::waits::BUILD;

pub const PROGRAMS_FOLDER: &str = "bin";
const PDF_NAME: &str = "PDFium";
const PDF_LICENCE: &str = "LICENSE";
const PDF_LICENCE_FOLDER: &str = "licenses";
const NO_PDF_LICENCE: &str = "the PDF library's LICENSE and its folder licenses lie neither beside it nor one folder \
                              above: unpack the archive of pdfium-binaries as it is, with both";
const OTHER_LICENCES: &str = "the texts of LICENSE and licenses are not those of the pinned PDF library: unpack its \
                              archive anew, whole";
pub const OUT_OF_PLACE: &str = "does not belong into the package: what is packed is built from the tracked sources, so remove \
                           what puts it there";
const TREE_CHANGED: &str = "the tree changed while the package was made: run the step again";
const OTHER_LIBRARY: &str = "is not the PDF library the gate is pinned to: the package step copies the pinned one";
const CRATES: &str = "/cargo";
pub const C_FLAGS: &str = "CFLAGS";
pub const TRIMMING: Option<&str> = if cfg!(windows) { Some("/d1trimfile:") } else { None };
const NO_HOST: &str = "rustc -vV names no host";
const NO_RELEASE: &str = "rustc -vV names no release";
const NO_STANDARD: &str = "the notice of the Rust standard library, which every program holds, could not be found";
pub const NO_TOOLCHAIN: &str = "rustc did not say where its toolchain lies, so nothing was built";
const STANDARD_NAME: &str = "the Rust standard library";
const STANDARD_NOTICE: &str = "share/doc/rust/COPYRIGHT-library.html";
const NO_SURVEY: &str = "the crates of the package could not be listed";

struct Unplaced {
    what: String,
    cause: io::Error,
}

pub struct Parcel {
    pub installs: &'static [Run],
    pub survey: Run,
    pub folder: &'static str,
    pub programs: &'static [&'static str],
    pub crates: &'static [&'static str],
    pub compiler: &'static str,
    pub licences: &'static str,
    pub latin: &'static [Latin],
    pub c_compiler: fn() -> io::Result<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewritten {
    pub folder: PathBuf,
    pub shown: &'static str,
}

pub struct Site<'a> {
    pub root: &'a Path,
    pub library: Option<&'a Path>,
    pub folders: &'a [Rewritten],
}

#[must_use]
pub fn outside(named: &dyn Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> Vec<Rewritten> {
    let build = named(BUILD_FOLDER).map(|folder| Rewritten { folder: folder.into(), shown: "/build" });
    let crates = tools::cargo_home(named("CARGO_HOME"), home).map(|folder| Rewritten { folder, shown: CRATES });
    build.into_iter().chain(crates).collect()
}

#[must_use]
pub fn library_file() -> String {
    format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}")
}

fn programs(parcel: &Parcel, site: &Site<'_>) -> PathBuf {
    site.root.join(parcel.folder).join(PROGRAMS_FOLDER)
}

fn together(texts: &[PathBuf]) -> io::Result<String> {
    let line = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(format!("{} {name}\n", hashed(&fs::read(path)?)))
    };
    let whole = texts.iter().map(line).collect::<io::Result<String>>()?;
    Ok(hashed(whole.as_bytes()))
}

fn licences(library: &Path) -> io::Result<Vec<PathBuf>> {
    let folders = library.parent().into_iter().chain(library.parent().and_then(Path::parent));
    let held = folders.map(Path::to_path_buf).find(|folder| folder.join(PDF_LICENCE).is_file());
    let held = held.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let listed = fs::read_dir(held.join(PDF_LICENCE_FOLDER))?.map(|entry| entry.map(|entry| entry.path()));
    let mut others = listed.collect::<io::Result<Vec<PathBuf>>>()?;
    others.retain(|path| path.is_file());
    others.sort();
    if others.is_empty() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    Ok(iter::once(held.join(PDF_LICENCE)).chain(others).collect())
}

fn stated(said: &str, key: &str, lacking: &'static str) -> io::Result<String> {
    let found = said.lines().find_map(|line| line.strip_prefix(key)).map(str::to_owned);
    found.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, lacking))
}

pub fn host(rustc: &mut Command) -> io::Result<String> {
    stated(&spoken("rustc", rustc.arg("-vV"))?, "host: ", NO_HOST)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Standard {
    pub release: String,
    pub notice: PathBuf,
}

pub fn standard(version: &mut Command, sysroot: &mut Command) -> io::Result<Standard> {
    let release = stated(&spoken("rustc", version.arg("-vV"))?, "release: ", NO_RELEASE)?;
    let held = spoken("rustc", sysroot.args(["--print", "sysroot"]))?;
    Ok(Standard { release, notice: Path::new(held.trim()).join(STANDARD_NOTICE) })
}

fn surveyed(parcel: &Parcel, site: &Site<'_>) -> io::Result<Value> {
    let host = host(&mut children::program(parcel.compiler))?;
    let mut survey = command(&parcel.survey, site.root);
    survey.current_dir(site.root).args(["--filter-platform", &host]);
    let said = spoken(parcel.survey.program, &mut survey)?;
    Ok(serde_json::from_str(&said)?)
}

pub fn written(parcel: &Parcel, site: &Site<'_>, library: &Path) -> Result<String, Vec<String>> {
    let texts = licences(library).map_err(|error| vec![format!("{NO_PDF_LICENCE} ({error})")])?;
    let held = together(&texts).map_err(|error| vec![format!("{NO_PDF_LICENCE} ({error})")])?;
    if held != parcel.licences {
        return Err(vec![format!("{OTHER_LICENCES} (their hash is {held})")]);
    }
    let compiler = || children::program(parcel.compiler);
    let standard =
        standard(&mut compiler(), &mut compiler()).map_err(|error| vec![format!("{NO_STANDARD}: {error}")])?;
    let survey = surveyed(parcel, site).map_err(|error| vec![format!("{NO_SURVEY}: {error}")])?;
    let noticed = [standard.notice];
    let beside = [
        Beside { name: PDF_NAME, version: PDF_VERSION, texts: &texts },
        Beside { name: STANDARD_NAME, version: &standard.release, texts: &noticed },
    ];
    notices(&site.root.join(OWN_LICENCE), &shipped(&survey, parcel.crates)?, &beside, parcel.latin)
}

fn builder(parcel: &Parcel, site: &Site<'_>) -> io::Result<Vec<Rewritten>> {
    let mut sysroot = children::program(parcel.compiler);
    let toolchain = spoken("rustc", sysroot.args(["--print", "sysroot"]))?;
    let mut found = vec![Rewritten { folder: site.root.to_path_buf(), shown: "/sift" }];
    found.extend(site.folders.iter().cloned());
    found.push(Rewritten { folder: PathBuf::from(toolchain.trim()), shown: "/rustc" });
    Ok(found)
}

#[must_use]
pub fn rewriting(folders: &[Rewritten]) -> String {
    let flag = |each: &Rewritten| format!("--remap-path-prefix={}={}", each.folder.display(), each.shown);
    children::flags(&folders.iter().map(flag).collect::<Vec<_>>())
}

#[must_use]
pub fn trimming(flag: Option<&str>, folders: &[Rewritten]) -> Option<String> {
    let above = folders.iter().find(|each| each.shown == CRATES)?.folder.parent()?;
    Some(format!("{}{}{MAIN_SEPARATOR}", flag?, above.display()))
}

fn place(parcel: &Parcel, site: &Site<'_>, library: &Path, text: &str) -> Result<(), Unplaced> {
    let folder = site.root.join(parcel.folder);
    let programs = programs(parcel, site);
    let failed = |what: &str| {
        let what = what.to_owned();
        move |cause: io::Error| Unplaced { what, cause }
    };
    fs::create_dir_all(&programs).map_err(failed(PROGRAMS_FOLDER))?;
    let bytes = fs::read(library).map_err(failed(&library_file()))?;
    fs::write(programs.join(library_file()), bytes).map_err(failed(&library_file()))?;
    fs::write(folder.join(NOTICES_FILE), text).map_err(failed(NOTICES_FILE))
}

fn library_faults(library: &Path) -> Vec<String> {
    match fs::read(library) {
        Ok(bytes) if tools::PDF.hashes.contains(&tools::fingerprint(&bytes).as_str()) => Vec::new(),
        Ok(_) => vec![format!("{} {OTHER_LIBRARY}", library.display())],
        Err(error) => vec![format!("{} cannot be read ({error}): the package step copies it", library.display())],
    }
}

fn notice_faults(notices: &Path, text: &str) -> Vec<String> {
    let shown = notices.display();
    match fs::read_to_string(notices) {
        Ok(held) if held == text => Vec::new(),
        Ok(_) => vec![format!("{shown} is not what the package step writes: it is generated, never edited by hand")],
        Err(error) => vec![format!("{shown} cannot be read ({error}): the package step writes it")],
    }
}

#[must_use]
pub fn faults(parcel: &Parcel, site: &Site<'_>, text: &str) -> Vec<String> {
    let programs = programs(parcel, site);
    let absent = parcel.programs.iter().map(|name| programs.join(format!("{name}{EXE_SUFFIX}")));
    let mut found: Vec<String> = absent
        .filter(|path| !path.is_file())
        .map(|path| format!("the package lacks the program {}: the package step installs it", path.display()))
        .collect();
    found.extend(library_faults(&programs.join(library_file())));
    found.extend(notice_faults(&site.root.join(parcel.folder).join(NOTICES_FILE), text));
    found
}

fn read(root: &Path, path: &str, sought: &Unwelcome) -> Vec<String> {
    match fs::read(root.join(path)) {
        Ok(bytes) => leaks::faults(path, &bytes, sought),
        Err(error) => vec![format!("{path} cannot be searched: {error}")],
    }
}

#[must_use]
pub fn content_faults(parcel: &Parcel, root: &Path, sought: &Unwelcome) -> Vec<String> {
    let (folder, library) = (parcel.folder, library_file());
    let within = |name: &str| format!("{folder}/{PROGRAMS_FOLDER}/{name}");
    let mut wanted: Vec<String> = parcel.programs.iter().map(|name| within(&format!("{name}{EXE_SUFFIX}"))).collect();
    wanted.push(format!("{folder}/{NOTICES_FILE}"));
    let listed = match walked(root, folder) {
        Ok(listed) => listed,
        Err(error) => return vec![format!("{folder} cannot be listed: {error}")],
    };
    let mut found = Vec::new();
    for path in listed.iter().filter(|path| **path != within(&library)) {
        if !wanted.contains(path) {
            found.push(format!("{path} {OUT_OF_PLACE}"));
        }
        found.extend(read(root, path, sought));
    }
    found
}

fn searched(parcel: &Parcel, root: &Path, builder: &[Rewritten]) -> Vec<String> {
    let folders = builder.iter().map(|each| each.folder.display().to_string()).collect();
    match Unwelcome::read(root, PUBLIC, folders) {
        Ok(sought) => content_faults(parcel, root, &sought),
        Err(unlisted) => vec![unlisted.to_string()],
    }
}

fn made(parcel: &Parcel, site: &Site<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let builder = match builder(parcel, site) {
        Ok(builder) => builder,
        Err(error) => return told(&[format!("{NO_TOOLCHAIN}: {error}")], say),
    };
    let install = |install: &Run| {
        let mut command = command(install, site.root);
        command.env(FLAGS_VARIABLE, rewriting(&builder));
        command.envs(trimming(TRIMMING, &builder).map(|flag| (C_FLAGS, flag)));
        command
    };
    if !parcel.installs.iter().all(|each| ran(&mut install(each), site.root, BUILD, say)) {
        return false;
    }
    let Some(library) = site.library else { return told(&tools::library_faults(&tools::PDF, None), say) };
    let text = match written(parcel, site, library) {
        Ok(text) => text,
        Err(faults) => return told(&faults, say),
    };
    if let Err(fault) = place(parcel, site, library, &text) {
        say(&format!("{} could not be put into the package: {}", fault.what, fault.cause));
        return false;
    }
    told(&[faults(parcel, site, &text), searched(parcel, site.root, &builder)].concat(), say)
}

fn record(parcel: &Parcel, root: &Path, tree: &str) -> io::Result<()> {
    if files_print(root)? != tree {
        return Err(io::Error::other(TREE_CHANGED));
    }
    records::write(root, parcel.folder, tree, &(parcel.c_compiler)()?)
}

pub fn packed(parcel: &Parcel, site: &Site<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let (root, folder) = (site.root, parcel.folder);
    let tree = match files_print(root) {
        Ok(tree) => tree,
        Err(error) => return told(&[format!("the tree cannot be read: {error}")], say),
    };
    if !cleared(&root.join(folder), folder, say) || !made(parcel, site, say) {
        return false;
    }
    match record(parcel, root, &tree) {
        Ok(()) => true,
        Err(error) => told(&[format!("what the package was made from could not be recorded: {error}")], say),
    }
}
