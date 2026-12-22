mod api;
mod approved;
mod bans;
mod binary;
mod comments;
mod audits;
mod bounds;
mod configs;
mod coverage;
mod debt;
mod docnames;
mod complexity;
mod duplicates;
mod excused;
mod expectations;
mod fixture;
mod folders;
mod guard;
mod globals;
mod hatches;
mod hazards;
mod layers;
mod ledger;
mod manifests;
mod methods;
mod names;
mod paths;
mod private;
mod proof;
mod survivors;
mod platform;
mod selection;
mod ratchet;
mod levels;
mod lookups;
mod running;
mod seal;
mod shapes;
mod staged;
mod sizes;
mod encoding;
mod sources;
mod steps;
mod structure;
mod surfaces;
mod syntax;
mod tools;
mod trials;
mod unrun;
mod notices;
mod package;
mod parcel;

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use xtask::sources::Source;
use xtask::syntax::Parsed;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn source(path: &str, text: &str) -> Source {
    Source { path: path.to_owned(), lines: text.lines().map(str::to_owned).collect() }
}

struct Unreadable {
    held: Option<fs::File>,
}

impl Unreadable {
    const fn held(&self) -> bool {
        self.held.is_some()
    }
}

#[cfg(windows)]
fn unreadable(path: &Path) -> io::Result<Unreadable> {
    use std::os::windows::fs::OpenOptionsExt;
    Ok(Unreadable { held: Some(fs::OpenOptions::new().read(true).share_mode(0).open(path)?) })
}

#[cfg(unix)]
fn unreadable(path: &Path) -> io::Result<Unreadable> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0))?;
    Ok(Unreadable { held: None })
}

fn repository(root: &Path) -> io::Result<()> {
    let status = Command::new("git").args(["init", "-q"]).current_dir(root).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other("git init failed")) }
}

fn put(root: &Path, path: &str, text: &str) -> io::Result<()> {
    let at = root.join(path);
    fs::create_dir_all(at.parent().unwrap_or(root))?;
    fs::write(at, text)
}

fn parsed_faults(sources: &[Source], check: fn(&[Parsed<'_>]) -> Vec<String>) -> Vec<String> {
    let trees = xtask::syntax::parse(sources);
    check(&trees.parsed)
}

fn failure<T>(result: io::Result<T>) -> String {
    result.err().map_or_else(String::new, |error| error.to_string())
}

fn real_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or_else(|| Path::new("."))
}

fn heard(act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> Heard {
    let mut said = Vec::new();
    let green = act(&mut |text| said.push(text.to_owned()));
    Heard { green, said }
}

#[derive(Debug, PartialEq, Eq)]
struct Heard {
    green: bool,
    said: Vec<String>,
}

fn owned(said: &[&str]) -> Vec<String> {
    said.iter().map(|text| (*text).to_owned()).collect()
}

fn pass(said: &[&str]) -> Heard {
    Heard { green: true, said: owned(said) }
}

fn fail(said: &[&str]) -> Heard {
    Heard { green: false, said: owned(said) }
}
