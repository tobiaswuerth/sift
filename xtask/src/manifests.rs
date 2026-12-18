use std::fs;
use std::io;
use std::path::Path;

pub const SHARED: &str = "a dependency is named here with `workspace = true`; its version lives in the root Cargo.toml";
pub const LINTED: &str =
    "a crate takes the workspace's lints whole: `[lints]` with `workspace = true` and nothing else";
pub const FIXED: &str = "a crate's manifest does not change how it is built or tested: the root Cargo.toml does that";
const BARRED_TABLES: &[&str] = &[
    "[lints.",
    "[[test]]",
    "[[bench]]",
    "[[example]]",
    "[profile",
    "[patch",
    "[replace",
    "[workspace",
    "[build-dependencies",
];
const BARRED_KEYS: &[&str] =
    &["build", "links", "harness", "autotests", "autobins", "autobenches", "autoexamples", "autolib", "test", "bench"];

fn key(line: &str) -> &str {
    line.split_once('=').map_or("", |(key, _)| key.trim())
}

struct Reader<'a> {
    path: &'a str,
    table: &'a str,
    linted: bool,
    found: Vec<String>,
}

impl<'a> Reader<'a> {
    fn heading(&mut self, number: usize, line: &'a str) {
        self.table = line;
        if BARRED_TABLES.iter().any(|barred| line.starts_with(barred)) {
            self.found.push(format!("{}:{number}: {line}: {FIXED}", self.path));
        }
    }

    fn entry(&mut self, number: usize, line: &str) {
        let named = key(line);
        let path = self.path;
        if self.table.ends_with("dependencies]") {
            if !line.contains("workspace = true") {
                self.found.push(format!("{path}:{number}: {named}: {SHARED}"));
            }
        } else if self.table == "[lints]" {
            self.linted |= line == "workspace = true";
            if line != "workspace = true" {
                self.found.push(format!("{path}:{number}: {line}: {LINTED}"));
            }
        } else if BARRED_KEYS.contains(&named) {
            self.found.push(format!("{path}:{number}: {named}: {FIXED}"));
        }
    }
}

fn table_faults(path: &str, text: &str) -> Vec<String> {
    let mut reader = Reader { path, table: "", linted: false, found: Vec::new() };
    for (number, line) in (1_usize..).zip(text.lines()).map(|(number, line)| (number, line.trim())) {
        if line.starts_with('[') {
            reader.heading(number, line);
        } else if !line.is_empty() {
            reader.entry(number, line);
        }
    }
    if !reader.linted {
        reader.found.push(format!("{path}: {LINTED}"));
    }
    reader.found
}

pub fn faults(root: &Path) -> io::Result<Vec<String>> {
    let mut found = Vec::new();
    let folder = root.join("crates");
    if !folder.is_dir() {
        return Ok(found);
    }
    let mut manifests: Vec<String> = Vec::new();
    for entry in fs::read_dir(folder)? {
        let manifest = entry?.path().join("Cargo.toml");
        if manifest.is_file() {
            let relative = manifest.strip_prefix(root).unwrap_or(&manifest);
            manifests.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    manifests.sort();
    for path in manifests {
        found.extend(table_faults(&path, &fs::read_to_string(root.join(&path))?));
    }
    Ok(found)
}
