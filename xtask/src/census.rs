use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use proc_macro2::{Ident, TokenStream, TokenTree};
use serde_json::Value;

use crate::children::program;
use crate::files::{relative, walked};
use crate::waits::{ANSWER, answered};

pub const UNRESOLVED: &str = "is no crate of the lockfile: declare it, let cargo resolve it, and ask again";
const GRAPH: &[&str] = &["metadata", "--format-version", "1", "--locked", "--offline", "--all-features"];
const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
const SCRIPT: &str = "custom-build";
const MACRO: &str = "proc-macro";
const UNSHIPPED: &[&str] = &["tests/", "benches/", "examples/"];
const RUST: &str = ".rs";
const BINARY_WITHIN: usize = 8 << 10;

struct Topic {
    name: &'static str,
    words: &'static [&'static str],
}

impl Topic {
    fn names(&self, word: &Ident) -> bool {
        self.words.iter().any(|known| word == known)
    }
}

const TOPICS: &[Topic] = &[
    Topic { name: "unsafe code", words: &["unsafe"] },
    Topic {
        name: "processes",
        words: &["Command", "CreateProcessW", "ShellExecuteW", "execve", "fork", "posix_spawn"],
    },
    Topic {
        name: "the network",
        words: &["TcpListener", "TcpStream", "UdpSocket", "UnixStream", "getaddrinfo", "reqwest", "ureq"],
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Member,
    Registry,
    Elsewhere,
}

pub struct Dependency {
    pub name: String,
    pub version: String,
    pub folder: PathBuf,
    pub origin: Origin,
    pub script: bool,
    pub compiled: bool,
}

pub fn graph(root: &Path) -> io::Result<Value> {
    let output = answered(program("cargo").current_dir(root).args(GRAPH), ANSWER)?;
    if output.status.success() {
        Ok(serde_json::from_slice(&output.stdout)?)
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()))
    }
}

fn origin(package: &Value, members: &[Value]) -> Origin {
    if package.get("id").is_some_and(|id| members.contains(id)) {
        Origin::Member
    } else if package.get("source").is_some_and(|source| source == REGISTRY) {
        Origin::Registry
    } else {
        Origin::Elsewhere
    }
}

fn dependency(package: &Value, members: &[Value]) -> Dependency {
    let text = |key: &str| package.get(key).and_then(Value::as_str).unwrap_or_default();
    let targets = package.get("targets").and_then(Value::as_array).into_iter().flatten();
    let kinds: Vec<&Value> =
        targets.filter_map(|target| target.get("kind")).filter_map(Value::as_array).flatten().collect();
    Dependency {
        name: text("name").to_owned(),
        version: text("version").to_owned(),
        folder: Path::new(text("manifest_path")).parent().unwrap_or_else(|| Path::new("")).to_path_buf(),
        origin: origin(package, members),
        script: kinds.iter().any(|kind| **kind == SCRIPT),
        compiled: kinds.iter().any(|kind| **kind == MACRO),
    }
}

#[must_use]
pub fn dependencies(graph: &Value) -> Vec<Dependency> {
    let listed = |key: &str| graph.get(key).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let members = listed("workspace_members");
    listed("packages").iter().map(|package| dependency(package, members)).collect()
}

fn gather(stream: TokenStream, words: &mut Vec<Ident>) {
    for tree in stream {
        match tree {
            TokenTree::Ident(word) if TOPICS.iter().any(|topic| topic.names(&word)) => words.push(word),
            TokenTree::Group(group) => gather(group.stream(), words),
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

#[derive(Default)]
struct Facts {
    lines: usize,
    words: Vec<Ident>,
    binary: Vec<String>,
    uncounted: Vec<String>,
}

impl Facts {
    fn read(&mut self, path: &str, bytes: &[u8]) {
        if bytes.iter().take(BINARY_WITHIN).any(|byte| *byte == 0) {
            self.binary.push(path.to_owned());
            return;
        }
        if !path.ends_with(RUST) || UNSHIPPED.iter().any(|aside| path.starts_with(aside)) {
            return;
        }
        let text = String::from_utf8_lossy(bytes);
        self.lines = self.lines.saturating_add(text.lines().count());
        match text.parse() {
            Ok(stream) => gather(stream, &mut self.words),
            Err(_) => self.uncounted.push(path.to_owned()),
        }
    }

    fn counted(&self) -> String {
        let count = |topic: &Topic| {
            let met = self.words.iter().filter(|word| topic.names(word)).count();
            format!("of {} {met}", topic.name)
        };
        TOPICS.iter().map(count).collect::<Vec<String>>().join(", ")
    }
}

fn listed(paths: &[String]) -> String {
    if paths.is_empty() { "none".to_owned() } else { paths.join(", ") }
}

pub fn said(dependency: &Dependency) -> io::Result<String> {
    let mut facts = Facts::default();
    let above = dependency.folder.parent().unwrap_or(&dependency.folder);
    for path in walked(above, &dependency.folder.to_string_lossy())? {
        let at = above.join(path);
        facts.read(&relative(&dependency.folder, &at), &fs::read(&at)?);
    }
    let script = if dependency.script { "a build script" } else { "no build script" };
    let compiled = if dependency.compiled { "a macro" } else { "no macro" };
    Ok(format!(
        "{} {}: {script}, {compiled}; {} lines of Rust; words {}; binary files: {}; files that are no Rust though named so: {}",
        dependency.name,
        dependency.version,
        facts.lines,
        facts.counted(),
        listed(&facts.binary),
        listed(&facts.uncounted)
    ))
}

fn surveyed(root: &Path, name: &str) -> io::Result<Vec<String>> {
    let graph = graph(root)?;
    dependencies(&graph).iter().filter(|dependency| dependency.name == name).map(said).collect()
}

pub fn told(root: &Path, name: &str, say: &mut dyn FnMut(&str)) -> bool {
    let lines = surveyed(root, name);
    match &lines {
        Ok(lines) if lines.is_empty() => say(&format!("{name} {UNRESOLVED}")),
        Ok(lines) => lines.iter().for_each(|line| say(line)),
        Err(error) => say(&format!("the census of {name} cannot be taken: {error}")),
    }
    lines.is_ok_and(|lines| !lines.is_empty())
}
