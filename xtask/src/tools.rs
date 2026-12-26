use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::children::{self, CHANNEL};
use crate::files::{git, git_folder};
use crate::seal::hashed;
use crate::waits::{ANSWER, answered};

pub struct Pinned {
    pub program: &'static str,
    pub arguments: &'static [&'static str],
    pub version: &'static str,
    pub install: &'static str,
}

const COMPILER_INSTALL: &str = "rustup toolchain install 1.100.1 --component clippy,rustfmt,llvm-tools";

pub const PINNED: &[Pinned] = &[
    Pinned {
        program: "rustc",
        arguments: &["--version"],
        version: "rustc 1.100.1 (20ddd0171 2026-11-25)",
        install: COMPILER_INSTALL,
    },
    Pinned {
        program: "cargo",
        arguments: &["--version"],
        version: "cargo 1.100.1 (3acc79c0c 2026-11-05)",
        install: COMPILER_INSTALL,
    },
    Pinned {
        program: "cargo",
        arguments: &["clippy", "--version"],
        version: "clippy 0.1.100 (20ddd01716 2026-11-25)",
        install: COMPILER_INSTALL,
    },
    Pinned {
        program: "cargo",
        arguments: &["fmt", "--version"],
        version: "rustfmt 1.11.0-stable (20ddd01716 2026-11-25)",
        install: COMPILER_INSTALL,
    },
    Pinned {
        program: "cargo",
        arguments: &["nextest", "--version"],
        version: "cargo-nextest 0.9.152",
        install: "cargo install cargo-nextest --version 0.9.152 --locked",
    },
    Pinned {
        program: "cargo",
        arguments: &["llvm-cov", "--version"],
        version: "cargo-llvm-cov 0.9.2",
        install: "cargo install cargo-llvm-cov --version 0.9.2 --locked",
    },
    Pinned {
        program: "cargo",
        arguments: &["deny", "--version"],
        version: "cargo-deny 0.22.1",
        install: "cargo install cargo-deny --version 0.22.1 --locked",
    },
    Pinned {
        program: "cargo-machete",
        arguments: &["--version"],
        version: "0.10.1",
        install: "cargo install cargo-machete --version 0.10.1 --locked",
    },
    Pinned {
        program: "cargo",
        arguments: &["mutants", "--version"],
        version: "cargo-mutants 27.1.0",
        install: "cargo install cargo-mutants --version 27.1.0 --locked",
    },
    Pinned {
        program: "cargo",
        arguments: &["vet", "--version"],
        version: "cargo-vet 0.10.5",
        install: "cargo install cargo-vet --version 0.10.5 --locked",
    },
    Pinned {
        program: "gitleaks",
        arguments: &["version"],
        version: "8.30.1",
        install: "install gitleaks 8.30.1 from its release page",
    },
];

#[must_use]
pub fn states(line: &str, version: &str) -> bool {
    let said: Vec<&str> = line.split_whitespace().collect();
    let wanted: Vec<&str> = version.split_whitespace().collect();
    !wanted.is_empty() && said.windows(wanted.len()).any(|words| words == wanted.as_slice())
}

pub struct Library {
    pub variable: &'static str,
    pub hashes: &'static [&'static str],
    pub install: &'static str,
}

const RUNTIME_INSTALL: &str = "download Microsoft's ONNX Runtime 1.32.0, the archives onnxruntime-win-x64-1.32.0.zip and \
onnxruntime-linux-x64-1.32.0.tgz of github.com/microsoft/onnxruntime/releases, unpack both outside the repository, set \
ORT_DYLIB_PATH to the library of this system (lib/onnxruntime.dll or lib/libonnxruntime.so.1.32.0) and, on Windows, \
ORT_DYLIB_PATH_LINUX to the Linux library as WSL sees it on a Windows drive (/mnt/d/...)";
const WINDOWS_RUNTIME: &str = "671463172bb78afb2790fbcbfbdf5340ddbbd242397855d0e5db67bc66a78a8d";
const LINUX_RUNTIME: &str = "13d7c89b62030f1ad467c102e3bf47bc77552a465eca41d2fb4aac68278daf59";

pub const RUNTIME: Library = Library {
    variable: "ORT_DYLIB_PATH",
    hashes: if cfg!(windows) { &[WINDOWS_RUNTIME] } else { &[LINUX_RUNTIME] },
    install: RUNTIME_INSTALL,
};
pub const RUNTIME_LINUX: Library =
    Library { variable: "ORT_DYLIB_PATH_LINUX", hashes: &[LINUX_RUNTIME], install: RUNTIME_INSTALL };

const PDF_INSTALL: &str = "download PDFium chromium/8179 of github.com/bblanchon/pdfium-binaries/releases, the archives \
pdfium-win-x64.tgz and pdfium-linux-x64.tgz, unpack both whole outside the repository (the package step takes \
LICENSE and the folder licenses from beside the library or one folder above), set PDFIUM_DYLIB_PATH to the library \
of this system (bin/pdfium.dll or lib/libpdfium.so) and, on Windows, PDFIUM_DYLIB_PATH_LINUX to the Linux library as \
WSL sees it on a Windows drive (/mnt/d/...)";
pub const PDF_VERSION: &str = "chromium/8179";
pub const PDF_LICENCES: &str = "700144d8f1a993c56e6f97fb0c24ba12";
const WINDOWS_PDF: &str = "ccabdc935b1465f11f3cda9c0e27ebb65708353b464ee7718ee1592111463c20";
const LINUX_PDF: &str = "61c66f2e319f2f9da12fab48ad58a6ec0f19edb86041e96947ba21ad86e402ac";

pub const PDF: Library = Library {
    variable: "PDFIUM_DYLIB_PATH",
    hashes: if cfg!(windows) { &[WINDOWS_PDF] } else { &[LINUX_PDF] },
    install: PDF_INSTALL,
};
pub const PDF_LINUX: Library =
    Library { variable: "PDFIUM_DYLIB_PATH_LINUX", hashes: &[LINUX_PDF], install: PDF_INSTALL };

pub struct Paired {
    pub here: Library,
    pub linux: Library,
}

pub const RUNTIME_PAIR: Paired = Paired { here: RUNTIME, linux: RUNTIME_LINUX };
pub const PDF_PAIR: Paired = Paired { here: PDF, linux: PDF_LINUX };
pub const LIBRARIES: &[Paired] = &[RUNTIME_PAIR, PDF_PAIR];

#[must_use]
pub fn fingerprint(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[must_use]
pub fn library_faults(library: &Library, named: Option<&Path>) -> Vec<String> {
    let (variable, install) = (library.variable, library.install);
    let Some(path) = named else { return vec![format!("{variable} is not set: {install}")] };
    let shown = path.display();
    match fs::read(path) {
        Err(error) => vec![format!("{variable} names {shown}, which cannot be read ({error}): {install}")],
        Ok(bytes) => {
            let held = fingerprint(&bytes);
            if library.hashes.contains(&held.as_str()) {
                return Vec::new();
            }
            vec![format!(
                "{variable} names {shown}, which is not the library the gate is pinned to (its hash is {held}): {install}"
            )]
        }
    }
}

fn unmounted(linux: &str) -> Option<PathBuf> {
    let rest = linux.strip_prefix("/mnt/")?;
    let (drive, path) = rest.split_once('/')?;
    let single = drive.len() == 1 && drive.chars().all(|letter| letter.is_ascii_alphabetic());
    single.then(|| PathBuf::from(format!("{}:/{path}", drive.to_uppercase())))
}

#[must_use]
pub fn paired_faults(paired: &Paired, host: &str, here: Option<&Path>, linux: Option<&str>) -> Vec<String> {
    let mut found = library_faults(&paired.here, here);
    if host == "linux" {
        return found;
    }
    let Some(seen) = linux else {
        found.extend(library_faults(&paired.linux, None));
        return found;
    };
    match unmounted(seen) {
        Some(windows) => found.extend(library_faults(&paired.linux, Some(&windows))),
        None => found.push(format!(
            "{} names {seen}, which WSL does not see on a Windows drive (/mnt/d/...): {}",
            paired.linux.variable, paired.linux.install
        )),
    }
    found
}

#[must_use]
pub fn faults(pinned: &[Pinned]) -> Vec<String> {
    let mut found = Vec::new();
    for tool in pinned {
        let output = answered(children::program(tool.program).args(tool.arguments), ANSWER);
        let said = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
        let held = said.as_deref().is_ok_and(|said| said.lines().next().is_some_and(|line| states(line, tool.version)));
        if !held {
            let found_text = said.unwrap_or_else(|error| format!("nothing ({error})"));
            let (version, install) = (tool.version, tool.install);
            found.push(format!("{} found `{found_text}`, the gate is pinned to {version}: {install}", tool.program));
        }
    }
    found
}

const TOOLCHAIN_FILE: &str = "rust-toolchain.toml";
const HOOKS: &str = "hooks";
pub const UNHOOKED: &str =
    "git runs no such hook here, so a commit passes unread: run `git config core.hooksPath hooks`";
pub const ATTRIBUTED: &str =
    "can hide a text from the scans that read git's patches, and no commit shows it: remove it";

#[must_use]
pub fn toolchain_faults(root: &Path) -> Vec<String> {
    let text = match fs::read_to_string(root.join(TOOLCHAIN_FILE)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{TOOLCHAIN_FILE} cannot be read: {error}")],
    };
    let parsed: Option<toml::Value> = toml::from_str(&text).ok();
    let channel = parsed.as_ref().and_then(|file| file.get("toolchain")?.get("channel")?.as_str()).unwrap_or("none");
    if channel == CHANNEL {
        return Vec::new();
    }
    vec![format!(
        "{TOOLCHAIN_FILE} names the toolchain {channel}, and the gate runs {CHANNEL}: raise CHANNEL in \
         xtask/src/children.rs and the versions in xtask/src/tools.rs with it"
    )]
}

fn hooked(root: &Path) -> io::Result<Vec<String>> {
    let run = PathBuf::from(git(root, &["rev-parse", "--path-format=absolute", "--git-path", HOOKS])?.trim());
    let mut found = Vec::new();
    for entry in fs::read_dir(root.join(HOOKS))? {
        let held = entry?;
        let wanted = hashed(&fs::read(held.path())?);
        if fs::read(run.join(held.file_name())).map(|bytes| hashed(&bytes)).ok() != Some(wanted) {
            found.push(format!("{HOOKS}/{}: {UNHOOKED}", held.file_name().to_string_lossy()));
        }
    }
    for stored in git(root, &["ls-files", "--stage", HOOKS])?.lines() {
        let named = stored.split_once('\t').filter(|(mode, _)| !mode.starts_with(STORED_TO_RUN));
        found.extend(named.map(|(_, path)| format!("{path} {NOT_RUNNABLE}")));
    }
    found.sort();
    let attributes = git(root, &["rev-parse", "--path-format=absolute", "--git-path", "info/attributes"])?;
    if Path::new(attributes.trim()).exists() {
        found.push(format!("{} {ATTRIBUTED}", attributes.trim()));
    }
    Ok(found)
}

#[must_use]
pub fn hook_faults(root: &Path) -> Vec<String> {
    hooked(root).unwrap_or_else(|error| vec![format!("the hooks of the repository cannot be read: {error}")])
}

const CARGO_FOLDER: &str = ".cargo";
const CARGO_SETTINGS: &[&str] = &["config.toml", "config"];
const HARMLESS_TABLES: &[&str] = &[
    "cache",
    "cargo-new",
    "credential-alias",
    "future-incompat-report",
    "http",
    "net",
    "registries",
    "registry",
    "term",
];
const HARMLESS_KEYS: &[&str] = &["build.jobs"];
const REFUSED_KEYS: &[&str] = &["net.offline"];
const STORED_TO_RUN: &str = "100755";
pub const NOT_RUNNABLE: &str = "is stored without the mark of a program, and git on Linux passes over such a hook: run \
                         `git update-index --chmod=+x` on it";
pub const SWAYED: &str = "which may change what the gate builds or runs: remove it. Cargo reads the settings of its \
                          home and of every folder above the checkout, and the gate lets them hold only the network \
                          (not `net.offline`), the terminal, the registries with their credentials and `build.jobs`; \
                          the step `linux` refuses any such file on its side";

#[must_use]
pub fn cargo_home(named: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    let named = named.filter(|named| !named.is_empty());
    named.map(PathBuf::from).or_else(|| home.map(|home| home.join(CARGO_FOLDER)))
}

pub struct Outer<'a> {
    pub cargo_home: Option<&'a Path>,
    pub main_checkout: Option<&'a Path>,
}

#[must_use]
pub fn applying(root: &Path, above: &Outer<'_>) -> Vec<PathBuf> {
    let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_gone| folder.to_path_buf());
    let own = above.main_checkout.map(real);
    let outer = root.ancestors().skip(1).filter(|folder| Some(real(folder)) != own);
    let named = outer.map(|folder| folder.join(CARGO_FOLDER)).chain(above.cargo_home.map(Path::to_path_buf));
    let mut folders: Vec<PathBuf> = named.collect();
    folders.sort();
    folders.dedup();
    folders
}

fn swaying(settings: &toml::Table) -> Vec<String> {
    let named = settings.iter().flat_map(|(name, held)| {
        let keys = held.as_table().map(|inner| inner.keys().map(|key| format!("{name}.{key}")).collect());
        let keys: Vec<String> = keys.unwrap_or_else(|| vec![name.clone()]);
        let harmless = HARMLESS_TABLES.contains(&name.as_str());
        keys.into_iter().filter(move |key| REFUSED_KEYS.contains(&key.as_str()) || !harmless)
    });
    named.filter(|key| !HARMLESS_KEYS.contains(&key.as_str())).collect()
}

#[must_use]
pub fn settings_faults(folders: &[PathBuf]) -> Vec<String> {
    let mut found = Vec::new();
    let named = folders.iter().flat_map(|folder| CARGO_SETTINGS.iter().map(|name| folder.join(name)));
    for path in named.filter(|path| path.is_file()) {
        let shown = path.display();
        let read = fs::read_to_string(&path).map_err(|error| error.to_string());
        match read.and_then(|text| text.parse::<toml::Table>().map_err(|error| error.message().to_owned())) {
            Ok(settings) => found.extend(swaying(&settings).iter().map(|key| format!("{shown} sets {key}, {SWAYED}"))),
            Err(error) => found.push(format!("{shown} cannot be read: {error}")),
        }
    }
    found
}

pub struct Kit<'a> {
    pub root: &'a Path,
    pub home: Option<PathBuf>,
    pub pinned: &'a [Pinned],
    pub libraries: &'a [Paired],
    pub host: &'a str,
    pub named: &'a dyn Fn(&str) -> Option<OsString>,
}

#[must_use]
pub fn kit_faults(kit: &Kit<'_>) -> Vec<String> {
    let mut found = toolchain_faults(kit.root);
    found.extend(hook_faults(kit.root));
    let home = cargo_home((kit.named)("CARGO_HOME"), kit.home.clone());
    let main = git_folder(kit.root).ok().and_then(|git| git.parent().map(Path::to_path_buf));
    let above = Outer { cargo_home: home.as_deref(), main_checkout: main.as_deref() };
    found.extend(settings_faults(&applying(kit.root, &above)));
    found.extend(faults(kit.pinned));
    for paired in kit.libraries {
        let here = (kit.named)(paired.here.variable).map(PathBuf::from);
        let linux = (kit.named)(paired.linux.variable).map(|path| path.to_string_lossy().into_owned());
        found.extend(paired_faults(paired, kit.host, here.as_deref(), linux.as_deref()));
    }
    found
}
