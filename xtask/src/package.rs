use std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX};
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::children;
use crate::coverage::spoken;
use crate::notices::{Beside, NOTICES_FILE, OWN_LICENCE, notices, shipped};
use crate::processes::{Run, command, ran, told};
use crate::tools;
use crate::waits::BUILD;

const PROGRAMS_FOLDER: &str = "bin";
const PDF_NAME: &str = "PDFium";
const PDF_VERSION: &str = "chromium/8179";
const PDF_LICENCE: &str = "LICENSE";
const PDF_LICENCES: &str = "licenses";
const NO_PDF_LICENCE: &str = "the PDF library's LICENSE and its folder licenses lie neither beside it nor one folder \
                              above: unpack the archive of pdfium-binaries as it is, with both";
const OTHER_LIBRARY: &str = "is not the PDF library the gate is pinned to: the package step copies the pinned one";
const NO_HOST: &str = "rustc -vV names no host";
const NO_RELEASE: &str = "rustc -vV names no release";
const NO_STANDARD: &str = "the notice of the Rust standard library, which every program holds, could not be found";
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
}

pub struct Site<'a> {
    pub root: &'a Path,
    pub library: Option<&'a Path>,
}

#[must_use]
pub fn library_file() -> String {
    format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}")
}

fn programs(parcel: &Parcel, site: &Site<'_>) -> PathBuf {
    site.root.join(parcel.folder).join(PROGRAMS_FOLDER)
}

fn licences(library: &Path) -> io::Result<Vec<PathBuf>> {
    let folders = library.parent().into_iter().chain(library.parent().and_then(Path::parent));
    let held = folders.map(Path::to_path_buf).find(|folder| folder.join(PDF_LICENCE).is_file());
    let held = held.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let listed = fs::read_dir(held.join(PDF_LICENCES))?.map(|entry| entry.map(|entry| entry.path()));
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
    let compiler = || children::program(parcel.compiler);
    let standard =
        standard(&mut compiler(), &mut compiler()).map_err(|error| vec![format!("{NO_STANDARD}: {error}")])?;
    let survey = surveyed(parcel, site).map_err(|error| vec![format!("{NO_SURVEY}: {error}")])?;
    let noticed = [standard.notice];
    let beside = [
        Beside { name: PDF_NAME, version: PDF_VERSION, texts: &texts },
        Beside { name: STANDARD_NAME, version: &standard.release, texts: &noticed },
    ];
    notices(&site.root.join(OWN_LICENCE), &shipped(&survey, parcel.crates)?, &beside)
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

#[must_use]
pub fn faults(parcel: &Parcel, site: &Site<'_>, text: &str) -> Vec<String> {
    let folder = site.root.join(parcel.folder);
    let programs = programs(parcel, site);
    let absent = parcel.programs.iter().map(|name| programs.join(format!("{name}{EXE_SUFFIX}")));
    let mut found: Vec<String> = absent
        .filter(|path| !path.is_file())
        .map(|path| format!("the package lacks the program {}: the package step installs it", path.display()))
        .collect();
    let library = programs.join(library_file());
    match fs::read(&library) {
        Ok(bytes) if tools::PDF.hashes.contains(&tools::fingerprint(&bytes).as_str()) => {}
        Ok(_) => found.push(format!("{} {OTHER_LIBRARY}", library.display())),
        Err(error) => found.push(format!("{} cannot be read ({error}): the package step copies it", library.display())),
    }
    let notices = folder.join(NOTICES_FILE);
    match fs::read_to_string(&notices) {
        Ok(held) if held == text => {}
        Ok(_) => found.push(format!(
            "{} is not what the package step writes: it is generated, never edited by hand",
            notices.display()
        )),
        Err(error) => found.push(format!("{} cannot be read ({error}): the package step writes it", notices.display())),
    }
    found
}

pub fn packed(parcel: &Parcel, site: &Site<'_>, say: &mut dyn FnMut(&str)) -> bool {
    if !parcel.installs.iter().all(|install| ran(&mut command(install, site.root), site.root, BUILD, say)) {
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
    told(&faults(parcel, site, &text), say)
}
