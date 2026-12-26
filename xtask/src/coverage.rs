use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::children;
use crate::waits::{self, ANSWER, answered};

const FOLDER: &str = "llvm-cov-target";
const EXTENSION: &str = "profraw";
const STEM: &str = "sift-";
const SPLIT: &str = "splits";
const WHOLE_ONES: &str = "--failure-mode=all";
const LIST: &str = "list";
const MOST_REAL_COUNT: u64 = i64::MAX.unsigned_abs();
const RUSTC_SILENT: &str = "rustc did not say where its sysroot and host are: the coverage tools are found there";
const TOOLS_ABSENT: &str = "llvm-cov and llvm-profdata are not in the toolchain: rustup component add llvm-tools";
pub const CUT_SHORT: &str = "is no whole profile and is left out: the process that wrote it was ended meanwhile";
pub const UNCOVERED: &str = "no test runs these lines: write a test, or remove them if nothing can reach them";

pub type Lines = BTreeMap<String, BTreeMap<u64, bool>>;

pub struct Tools {
    cov: PathBuf,
    profdata: PathBuf,
}

#[must_use]
pub fn covered(root: &Path, folder: &Path, packages: &[&str], say: &mut dyn FnMut(&str)) -> bool {
    let groups = match grouped(folder) {
        Ok(groups) => groups,
        Err(error) => {
            say(&format!("the profiles under {} cannot be listed: {error}", folder.display()));
            return false;
        }
    };
    if groups.is_empty() {
        say(&format!("the tests wrote no profile under {}: there is nothing to measure", folder.display()));
        return false;
    }
    let Some(tools) = Tools::found(say) else { return false };
    let objects = match executables(folder) {
        Ok(objects) => objects,
        Err(error) => {
            say(&format!("the programs under {} cannot be listed: {error}", folder.display()));
            return false;
        }
    };
    if objects.is_empty() {
        say(&format!("no program lies under {} to read the profiles against", folder.display()));
        return false;
    }
    let work = folder.join(SPLIT);
    if let Err(error) = fs::create_dir_all(&work) {
        say(&format!("{} cannot be made: {error}", work.display()));
        return false;
    }
    let survey = Survey { root, work: &work, tools: &tools, objects: &objects, packages };
    let mut lines = Lines::new();
    for (key, files) in &groups {
        if !collected(&survey, key, files, &mut lines, say) {
            return false;
        }
    }
    let missing = gaps(&lines);
    for line in &missing {
        say(line);
    }
    missing.is_empty()
}

struct Survey<'a> {
    root: &'a Path,
    work: &'a Path,
    tools: &'a Tools,
    objects: &'a [PathBuf],
    packages: &'a [&'a str],
}

impl Tools {
    fn found(say: &mut dyn FnMut(&str)) -> Option<Self> {
        let mut sysroot = children::program("rustc");
        sysroot.args(["--print", "sysroot"]);
        let sysroot = spoken("rustc", &mut sysroot).ok();
        let mut version = children::program("rustc");
        version.arg("-vV");
        let host = spoken("rustc", &mut version).ok().as_deref().and_then(hosted);
        located(sysroot.as_deref(), host.as_deref(), say)
    }
}

fn hosted(version: &str) -> Option<String> {
    version.lines().find_map(|line| line.strip_prefix("host: ")).map(str::to_owned)
}

#[must_use]
pub fn located(sysroot: Option<&str>, host: Option<&str>, say: &mut dyn FnMut(&str)) -> Option<Tools> {
    let (Some(sysroot), Some(host)) = (sysroot, host) else {
        say(RUSTC_SILENT);
        return None;
    };
    let bin = Path::new(sysroot.trim()).join("lib").join("rustlib").join(host.trim()).join("bin");
    let suffix = std::env::consts::EXE_SUFFIX;
    let cov = bin.join(format!("llvm-cov{suffix}"));
    let profdata = bin.join(format!("llvm-profdata{suffix}"));
    if !(cov.is_file() && profdata.is_file()) {
        say(&format!("{TOOLS_ABSENT}: {} holds no llvm-cov and llvm-profdata", bin.display()));
        return None;
    }
    Some(Tools { cov, profdata })
}

pub fn spoken(program: &str, command: &mut Command) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&succeeded(program, command)?.stdout).into_owned())
}

fn succeeded(program: &str, command: &mut Command) -> io::Result<Output> {
    let output = answered(command, ANSWER).map_err(|error| io::Error::other(waits::fault(program, &error)))?;
    if output.status.success() {
        return Ok(output);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(format!("{program} failed: {}", said.trim())))
}

#[must_use]
pub fn folder(root: &Path, target: Option<&OsStr>) -> PathBuf {
    let base = match target {
        Some(value) if Path::new(value).is_absolute() => PathBuf::from(value),
        Some(value) => root.join(value),
        None => root.join("target"),
    };
    base.join(FOLDER)
}

fn collected(survey: &Survey<'_>, key: &str, files: &[PathBuf], lines: &mut Lines, say: &mut dyn FnMut(&str)) -> bool {
    let profdata = survey.work.join(format!("{key}.profdata"));
    match merge(survey.tools, files, &profdata) {
        Ok(cut) => cut.iter().for_each(|path| say(&format!("{path} {CUT_SHORT}"))),
        Err(error) => {
            say(&error.to_string());
            return false;
        }
    }
    match exported(survey.tools, &profdata, survey.objects) {
        Ok(text) => {
            fold(lines, &text, survey.root, survey.packages);
            true
        }
        Err(error) => {
            say(&error.to_string());
            false
        }
    }
}

fn merge(tools: &Tools, files: &[PathBuf], out: &Path) -> io::Result<Vec<String>> {
    let listed: Vec<String> = files.iter().map(|file| file.display().to_string()).collect();
    let list = out.with_extension(LIST);
    fs::write(&list, listed.join("\n"))?;
    let mut command = children::program(&tools.profdata);
    command.arg("merge").arg("-sparse").arg(WHOLE_ONES).arg("-f").arg(&list).arg("-o").arg(out);
    let program = tools.profdata.display().to_string();
    let warned = String::from_utf8_lossy(&succeeded(&program, &mut command)?.stderr).into_owned();
    Ok(warned.lines().filter_map(cut).map(str::to_owned).collect())
}

fn cut(warning: &str) -> Option<&str> {
    let rest = warning.strip_prefix("warning: ")?;
    let named = format!(".{EXTENSION}");
    let end = rest.find(&format!("{named}: "))?.checked_add(named.len())?;
    rest.get(..end)
}

fn exported(tools: &Tools, profdata: &Path, objects: &[PathBuf]) -> io::Result<String> {
    let mut command = children::program(&tools.cov);
    command.args(["export", "--format=lcov"]).arg("--instr-profile").arg(profdata);
    for object in objects {
        command.arg("--object").arg(object);
    }
    let program = tools.cov.display().to_string();
    spoken(&program, &mut command)
}

pub fn fold(lines: &mut Lines, text: &str, root: &Path, packages: &[&str]) {
    let root = root.to_string_lossy().replace('\\', "/");
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("SF:") {
            current = measured(path, &root, packages);
        } else if let Some(entry) = line.strip_prefix("DA:") {
            if let (Some(file), Some(found)) = (current.as_ref(), counted(entry)) {
                let seen = lines.entry(file.clone()).or_default().entry(found.number).or_insert(false);
                *seen = *seen || (1..=MOST_REAL_COUNT).contains(&found.count);
            }
        } else if line == "end_of_record" {
            current = None;
        }
    }
}

fn measured(path: &str, root: &str, packages: &[&str]) -> Option<String> {
    let relative = path.replace('\\', "/").strip_prefix(root)?.trim_start_matches('/').to_owned();
    if relative.is_empty() || relative.starts_with("target/") {
        return None;
    }
    let excluded = relative.split('/').any(|part| matches!(part, "tests" | "examples" | "benches"));
    let file = relative.rsplit('/').next().unwrap_or_default();
    let test = file == "tests.rs" || file.ends_with("_tests.rs");
    let asked = packages.is_empty()
        || packages.iter().any(|folder| relative.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/')));
    (!excluded && !test && asked).then_some(relative)
}

struct Entry {
    number: u64,
    count: u64,
}

fn counted(entry: &str) -> Option<Entry> {
    let mut parts = entry.split(',');
    let number = parts.next()?.parse().ok()?;
    let count = parts.next()?.parse().ok()?;
    Some(Entry { number, count })
}

#[must_use]
pub fn gaps(lines: &Lines) -> Vec<String> {
    let mut found = Vec::new();
    for (path, entries) in lines {
        let missing: Vec<u64> = entries.iter().filter_map(|(number, covered)| (!covered).then_some(*number)).collect();
        if !missing.is_empty() {
            found.push(format!("{path}: {}: {UNCOVERED}", spans(&missing)));
        }
    }
    found
}

fn spans(numbers: &[u64]) -> String {
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for &number in numbers {
        match runs.last_mut() {
            Some((_, end)) if number == end.saturating_add(1) => *end = number,
            _ => runs.push((number, number)),
        }
    }
    runs.iter().map(|&(start, end)| span(start, end)).collect::<Vec<_>>().join(", ")
}

fn span(start: u64, end: u64) -> String {
    if start == end { start.to_string() } else { format!("{start}-{end}") }
}

pub fn grouped(folder: &Path) -> io::Result<BTreeMap<String, Vec<PathBuf>>> {
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let read = match fs::read_dir(folder) {
        Ok(read) => read,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(groups),
        Err(error) => return Err(error),
    };
    for entry in read {
        let path = entry?.path();
        if let Some(key) = keyed(&path) {
            groups.entry(key).or_default().push(path);
        }
    }
    Ok(groups)
}

fn keyed(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(EXTENSION)?.strip_suffix('.')?;
    let rest = stem.strip_prefix(STEM)?;
    let key = rest.split_once('_').map_or(rest, |(key, _)| key);
    (!key.is_empty()).then(|| key.to_owned())
}

pub fn executables(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let build = folder.join("debug").join("build");
    let mut found = Vec::new();
    for package in directories(&build)? {
        for unit in directories(&package)? {
            found.extend(programs_of(&unit.join("out"))?);
        }
    }
    found.sort();
    Ok(found)
}

fn programs_of(out: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for path in directories(out)? {
        let named =
            path.file_name().and_then(|name| name.to_str()).is_some_and(|name| !name.starts_with("build_script"));
        if named && programs(&path)? {
            found.push(path);
        }
    }
    Ok(found)
}

fn directories(at: &Path) -> io::Result<Vec<PathBuf>> {
    let read = match fs::read_dir(at) {
        Ok(read) => read,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in read {
        found.push(entry?.path());
    }
    Ok(found)
}

fn programs(path: &Path) -> io::Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let mut limited = fs::File::open(path)?.take(4);
    let mut magic = Vec::new();
    limited.read_to_end(&mut magic)?;
    Ok(magic.starts_with(b"MZ") || magic.starts_with(b"\x7fELF"))
}
