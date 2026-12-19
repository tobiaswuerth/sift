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
