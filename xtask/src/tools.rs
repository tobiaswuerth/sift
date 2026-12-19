use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Pinned {
    pub program: &'static str,
    pub arguments: &'static [&'static str],
    pub version: &'static str,
    pub install: &'static str,
}

pub const PINNED: &[Pinned] = &[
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

pub const RUNTIME: Library =
    Library { variable: "ORT_DYLIB_PATH", hashes: &[WINDOWS_RUNTIME, LINUX_RUNTIME], install: RUNTIME_INSTALL };
pub const RUNTIME_LINUX: Library =
    Library { variable: "ORT_DYLIB_PATH_LINUX", hashes: &[LINUX_RUNTIME], install: RUNTIME_INSTALL };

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
pub fn runtime_faults(host: &str, here: Option<&Path>, linux: Option<&str>) -> Vec<String> {
    let mut found = library_faults(&RUNTIME, here);
    if host == "linux" {
        return found;
    }
    let Some(seen) = linux else {
        found.extend(library_faults(&RUNTIME_LINUX, None));
        return found;
    };
    match unmounted(seen) {
        Some(windows) => found.extend(library_faults(&RUNTIME_LINUX, Some(&windows))),
        None => found.push(format!(
            "{} names {seen}, which WSL does not see on a Windows drive (/mnt/d/...): {}",
            RUNTIME_LINUX.variable, RUNTIME_LINUX.install
        )),
    }
    found
}

#[must_use]
pub fn faults(pinned: &[Pinned]) -> Vec<String> {
    let mut found = Vec::new();
    for tool in pinned {
        let output = Command::new(tool.program).args(tool.arguments).output();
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
