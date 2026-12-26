use std::fs;
use std::io;
use std::path::Path;

use toml::{Table, Value};

pub const SHARED: &str = "a dependency is named here with `workspace = true`; its version lives in the root Cargo.toml";
pub const LINTED: &str =
    "a crate takes the workspace's lints whole: `[lints]` with `workspace = true` and nothing else";
pub const FIXED: &str = "a crate's manifest does not change how it is built or tested: the root Cargo.toml does that";
pub const INHERITED: &str = "a crate takes this from the workspace: write `KEY.workspace = true`";
pub const PLACED: &str = "a target is a file under the crate's src folder";
pub const PLATFORM: &str = "a platform section names `cfg(windows)` or `cfg(unix)`";
pub const UNREADABLE: &str = "is no TOML Cargo reads the same way";
pub const MISNAMED: &str = "a crate is named sift- and its folder's name, the gate tool xtask";

const TOP_KEYS: &[&str] = &["package", "lib", "bin", "dependencies", "dev-dependencies", "target", "features", "lints"];
const PACKAGE_KEYS: &[&str] = &["name", "version", "edition", "rust-version", "license", "publish"];
const FROM_WORKSPACE: &[&str] = &["version", "edition", "rust-version", "license", "publish"];
const TARGET_KEYS: &[&str] = &["name", "path"];
const LIBRARY_TARGET: &str = "lib";
const ROOT_MANIFEST: &str = "Cargo.toml";
pub const LIBRARY_RENAMED: &str =
    "a library keeps the name of its crate, by which the bans and the layers know it: remove the key";
const DEPENDENCY_KEYS: &[&str] = &["workspace", "features", "optional"];
const DEPENDENCY_TABLES: &[&str] = &["dependencies", "dev-dependencies"];
const PLATFORM_SECTIONS: &[&str] = &["cfg(windows)", "cfg(unix)"];

struct Reader<'a> {
    path: &'a str,
    found: Vec<String>,
}

fn inherits(value: Option<&Value>) -> bool {
    let table = value.and_then(Value::as_table);
    table.is_some_and(|table| table.len() == 1 && table.get("workspace").and_then(Value::as_bool) == Some(true))
}

impl Reader<'_> {
    fn fault(&mut self, what: &str, said: &str) {
        self.found.push(format!("{}: {what}: {said}", self.path));
    }

    fn keys(&mut self, table: &Table, allowed: &[&str], within: &str, said: &str) {
        for key in table.keys().filter(|key| !allowed.contains(&key.as_str())) {
            self.fault(&format!("{within}{key}"), said);
        }
    }

    fn package(&mut self, package: Option<&Table>, wanted: &str) {
        let Some(package) = package else { return self.fault("[package]", FIXED) };
        self.keys(package, PACKAGE_KEYS, "package.", FIXED);
        for key in FROM_WORKSPACE.iter().filter(|key| !inherits(package.get(**key))) {
            self.fault(&format!("package.{key}"), INHERITED);
        }
        if package.get("name").and_then(Value::as_str) != Some(wanted) {
            self.fault("package.name", MISNAMED);
        }
    }

    fn target(&mut self, target: &Value, within: &str) {
        let Some(target) = target.as_table() else { return self.fault(within, PLACED) };
        self.keys(target, TARGET_KEYS, &format!("{within}."), FIXED);
        if within == LIBRARY_TARGET && target.contains_key("name") {
            self.fault(&format!("{within}.name"), LIBRARY_RENAMED);
        }
        let path = target.get("path").and_then(Value::as_str).unwrap_or("src/");
        if !path.starts_with("src/") || path.contains('\\') || path.split('/').any(|part| part == "..") {
            self.fault(&format!("{within}.path"), PLACED);
        }
    }

    fn dependencies(&mut self, dependencies: &Table, within: &str) {
        for (name, dependency) in dependencies {
            let listed = dependency.as_table();
            let shared = listed.and_then(|listed| listed.get("workspace")).and_then(Value::as_bool) == Some(true);
            let known = listed.is_some_and(|listed| listed.keys().all(|key| DEPENDENCY_KEYS.contains(&key.as_str())));
            if !shared || !known {
                self.fault(&format!("{within}.{name}"), SHARED);
            }
        }
    }

    fn dependency_tables(&mut self, holder: &Table, within: &str) {
        for kind in DEPENDENCY_TABLES {
            if let Some(listed) = holder.get(*kind).and_then(Value::as_table) {
                self.dependencies(listed, &format!("{within}{kind}"));
            }
        }
    }

    fn platforms(&mut self, platforms: &Table) {
        for (platform, sections) in platforms {
            if !PLATFORM_SECTIONS.contains(&platform.as_str()) {
                self.fault(&format!("target.{platform}"), PLATFORM);
            }
            let Some(sections) = sections.as_table() else { continue };
            self.keys(sections, DEPENDENCY_TABLES, &format!("target.{platform}."), FIXED);
            self.dependency_tables(sections, &format!("target.{platform}."));
        }
    }

    fn read(&mut self, manifest: &Table, wanted: &str) {
        self.keys(manifest, TOP_KEYS, "", FIXED);
        self.package(manifest.get("package").and_then(Value::as_table), wanted);
        if let Some(library) = manifest.get("lib") {
            self.target(library, "lib");
        }
        let programs = manifest.get("bin").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        for program in programs {
            self.target(program, "bin");
        }
        self.dependency_tables(manifest, "");
        if let Some(platforms) = manifest.get("target").and_then(Value::as_table) {
            self.platforms(platforms);
        }
        if !inherits(manifest.get("lints")) {
            self.fault("lints", LINTED);
        }
    }
}

#[must_use]
pub fn manifest_faults(path: &str, text: &str) -> Vec<String> {
    let mut reader = Reader { path, found: Vec::new() };
    let folder = path.trim_end_matches("/Cargo.toml");
    let wanted = folder.strip_prefix("crates/").map_or_else(|| folder.to_owned(), |name| format!("sift-{name}"));
    match text.parse::<Table>() {
        Ok(manifest) => reader.read(&manifest, &wanted),
        Err(error) => reader.fault(&error.to_string().replace('\n', " "), UNREADABLE),
    }
    reader.found
}

#[must_use]
pub fn shared_faults(text: &str) -> Vec<String> {
    let shared =
        text.parse::<Table>().ok().and_then(|root| root.get("workspace")?.get("dependencies")?.as_table().cloned());
    let renamed = shared.into_iter().flatten().filter(|(_, need)| need.get("package").is_some());
    renamed.map(|(name, _)| format!("{ROOT_MANIFEST}: {name}.package: {LIBRARY_RENAMED}")).collect()
}

pub fn faults(root: &Path) -> io::Result<Vec<String>> {
    let mut manifests = vec!["xtask/Cargo.toml".to_owned()];
    let folder = root.join("crates");
    if folder.is_dir() {
        for entry in fs::read_dir(folder)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            manifests.push(format!("crates/{name}/Cargo.toml"));
        }
    }
    manifests.retain(|path| root.join(path).is_file());
    manifests.sort();
    let mut found = Vec::new();
    for path in manifests {
        found.extend(manifest_faults(&path, &fs::read_to_string(root.join(&path))?));
    }
    if root.join(ROOT_MANIFEST).is_file() {
        found.extend(shared_faults(&fs::read_to_string(root.join(ROOT_MANIFEST))?));
    }
    Ok(found)
}
