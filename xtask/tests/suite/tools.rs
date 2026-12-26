use std::ffi::OsString;
use std::process::Command;

use xtask::tools::{self, Kit, PINNED, Pinned, UNHOOKED, hook_faults, kit_faults, toolchain_faults};

const HELD_HASH: &str = "bf1e847c34d7990e6da83e4d3f557a6fa05aa98fc2d96bb39937f369785557cc";

use crate::{Tested, put};

#[test]
fn a_tool_whose_version_line_holds_the_pinned_version_passes_and_another_is_named() -> Tested {
    let shown = String::from_utf8_lossy(&Command::new("cargo").arg("--version").output()?.stdout).trim().to_owned();
    let held = Pinned { program: "cargo", arguments: &["--version"], version: "cargo ", install: "rustup" };
    let other = Pinned { program: "cargo", arguments: &["--version"], version: "cargo 0.0.0", install: "rustup" };
    let absent = Pinned { program: "no-such-tool-for-the-gate", arguments: &[], version: "1", install: "fetch it" };
    let faults = tools::faults(&[held, other, absent]);
    assert_eq!(faults.first(), Some(&format!("cargo found `{shown}`, the gate is pinned to cargo 0.0.0: rustup")));
    let why = crate::failure(Command::new("no-such-tool-for-the-gate").status());
    let missing = format!("no-such-tool-for-the-gate found `nothing ({why})`, the gate is pinned to 1: fetch it");
    assert_eq!(faults.get(1), Some(&missing));
    assert_eq!(faults.len(), 2);
    Ok(())
}

#[test]
fn the_gate_pins_every_tool_it_runs_and_says_how_to_install_it() {
    let pinned: Vec<&str> = PINNED.iter().map(|tool| tool.version).collect();
    assert_eq!(
        pinned,
        [
            "rustc 1.100.1 (20ddd0171 2026-11-25)",
            "cargo 1.100.1 (3acc79c0c 2026-11-05)",
            "clippy 0.1.100 (20ddd01716 2026-11-25)",
            "rustfmt 1.11.0-stable (20ddd01716 2026-11-25)",
            "cargo-nextest 0.9.152",
            "cargo-llvm-cov 0.9.2",
            "cargo-deny 0.22.1",
            "0.10.1",
            "cargo-mutants 27.1.0",
            "cargo-vet 0.10.5",
            "8.30.1"
        ]
    );
    assert_eq!(
        PINNED.iter().filter(|tool| tool.install.contains(tool.version.rsplit(' ').next().unwrap_or_default())).count(),
        7
    );
    let compiler = "rustup toolchain install 1.100.1 --component clippy,rustfmt,llvm-tools";
    assert_eq!(PINNED.iter().filter(|tool| tool.install == compiler).count(), 4);
}

#[test]
fn a_version_counts_only_as_whole_words_in_the_first_line() {
    use xtask::tools::states;
    assert!(states("cargo-nextest 0.9.152 (abc 2026-01-01)", "cargo-nextest 0.9.152"));
    assert!(states("gitleaks version 8.30.1", "8.30.1"));
    assert!(!states("cargo-machete 0.10.12", "0.10.1"));
    assert!(!states("cargo-machete 10.10.1", "0.10.1"));
    assert!(!states("cargo-nextest 0.9.152", ""));
}

#[test]
fn a_library_named_by_its_variable_passes_only_with_a_pinned_hash() -> Tested {
    use xtask::tools::{Library, fingerprint, library_faults};
    let folder = tempfile::tempdir()?;
    let library = folder.path().join("runtime.bin");
    std::fs::write(&library, b"an example runtime")?;
    let held = fingerprint(b"an example runtime");
    assert_eq!(held, "bf1e847c34d7990e6da83e4d3f557a6fa05aa98fc2d96bb39937f369785557cc");
    let pinned = Library { variable: "EXAMPLE_RUNTIME", hashes: &["0000", HELD_HASH], install: "unpack it" };
    assert_eq!(library_faults(&pinned, Some(&library)), Vec::<String>::new());
    assert_eq!(library_faults(&pinned, None), ["EXAMPLE_RUNTIME is not set: unpack it"]);
    let other = Library { hashes: &["0000"], ..pinned };
    let shown = library.display();
    let wrong = format!(
        "EXAMPLE_RUNTIME names {shown}, which is not the library the gate is pinned to (its hash is {held}): unpack it"
    );
    assert_eq!(library_faults(&other, Some(&library)), [wrong]);
    let absent = folder.path().join("absent.bin");
    let unread = library_faults(&pinned, Some(&absent));
    assert_eq!(unread.len(), 1);
    assert_eq!(
        unread
            .first()
            .map(|fault| fault
                .starts_with(&format!("EXAMPLE_RUNTIME names {}, which cannot be read (", absent.display()))),
        Some(true)
    );
    Ok(())
}

#[test]
fn the_runtime_is_checked_for_this_host_and_on_windows_also_for_wsl_on_a_windows_drive() {
    use xtask::tools::{RUNTIME, RUNTIME_LINUX, RUNTIME_PAIR, paired_faults};
    let unset = |library: &xtask::tools::Library| format!("{} is not set: {}", library.variable, library.install);
    assert_eq!(paired_faults(&RUNTIME_PAIR, "linux", None, None), [unset(&RUNTIME)]);
    assert_eq!(paired_faults(&RUNTIME_PAIR, "windows", None, None), [unset(&RUNTIME), unset(&RUNTIME_LINUX)]);
    let elsewhere = format!(
        "ORT_DYLIB_PATH_LINUX names /opt/runtime/libexample.so, which WSL does not see on a Windows drive (/mnt/d/...): {}",
        RUNTIME_LINUX.install
    );
    assert_eq!(
        paired_faults(&RUNTIME_PAIR, "windows", None, Some("/opt/runtime/libexample.so")).get(1),
        Some(&elsewhere)
    );
    let shared = format!(
        "ORT_DYLIB_PATH_LINUX names /mnt/wsl/runtime/libexample.so, which WSL does not see on a Windows drive (/mnt/d/...): {}",
        RUNTIME_LINUX.install
    );
    assert_eq!(
        paired_faults(&RUNTIME_PAIR, "windows", None, Some("/mnt/wsl/runtime/libexample.so")).get(1),
        Some(&shared)
    );
    let mapped = paired_faults(&RUNTIME_PAIR, "windows", None, Some("/mnt/q/example/libexample.so"));
    let unread = "ORT_DYLIB_PATH_LINUX names Q:/example/libexample.so, which cannot be read (";
    assert_eq!(mapped.get(1).map(|fault| fault.starts_with(unread)), Some(true));
}

#[test]
fn the_pdf_library_is_pinned_like_the_runtime_and_checked_under_its_own_variables() {
    use xtask::tools::{LIBRARIES, PDF, PDF_LINUX, PDF_PAIR, PDF_VERSION, paired_faults};
    let named = format!("download PDFium {PDF_VERSION} of github.com/bblanchon/pdfium-binaries/releases, ");
    assert!(PDF.install.starts_with(&named) && PDF_LINUX.install == PDF.install, "{}", PDF.install);
    let unset = |library: &xtask::tools::Library| format!("{} is not set: {}", library.variable, library.install);
    assert_eq!(paired_faults(&PDF_PAIR, "linux", None, None), [unset(&PDF)]);
    assert_eq!(paired_faults(&PDF_PAIR, "windows", None, None), [unset(&PDF), unset(&PDF_LINUX)]);
    let variables: Vec<&str> =
        LIBRARIES.iter().flat_map(|paired| [paired.here.variable, paired.linux.variable]).collect();
    assert_eq!(variables, ["ORT_DYLIB_PATH", "ORT_DYLIB_PATH_LINUX", "PDFIUM_DYLIB_PATH", "PDFIUM_DYLIB_PATH_LINUX"]);
}

#[test]
fn the_library_of_the_other_platform_is_not_the_one_of_this_host() {
    use xtask::tools::LIBRARIES;
    for paired in LIBRARIES {
        assert_eq!((paired.here.hashes.len(), paired.linux.hashes.len()), (1, 1));
        assert_eq!(paired.here.hashes == paired.linux.hashes, cfg!(unix), "{}", paired.here.variable);
    }
}

#[test]
fn a_toolchain_file_that_names_another_compiler_than_the_gate_runs_is_a_fault() -> Tested {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let why = crate::failure(std::fs::read_to_string(root.join("rust-toolchain.toml")));
    assert_eq!(toolchain_faults(root), [format!("rust-toolchain.toml cannot be read: {why}")]);
    put(root, "rust-toolchain.toml", "[toolchain]\nchannel = \"1.100.1\"\n")?;
    assert_eq!(toolchain_faults(root), Vec::<String>::new());
    let raised = |channel: &str| {
        format!(
            "rust-toolchain.toml names the toolchain {channel}, and the gate runs 1.100.1: raise CHANNEL in \
             xtask/src/children.rs and the versions in xtask/src/tools.rs with it"
        )
    };
    put(root, "rust-toolchain.toml", "[toolchain]\nchannel = \"stable\"\n")?;
    assert_eq!(toolchain_faults(root), [raised("stable")]);
    put(root, "rust-toolchain.toml", "[toolchain]\n")?;
    assert_eq!(toolchain_faults(root), [raised("none")]);
    assert_eq!(toolchain_faults(crate::real_root()), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_checkout_in_which_git_runs_no_hook_of_the_repository_is_a_fault() -> Tested {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let unread = hook_faults(root);
    assert_eq!(unread.len(), 1);
    assert!(unread.first().is_some_and(|fault| fault.starts_with("the hooks of the repository cannot be read: ")));
    put(root, "hooks/pre-commit", "#!/bin/sh\nexec example\n")?;
    put(root, "hooks/commit-msg", "#!/bin/sh\nexec example message\n")?;
    let idle = |name: &str| format!("hooks/{name}: {UNHOOKED}");
    assert_eq!(hook_faults(root), [idle("commit-msg"), idle("pre-commit")]);
    assert!(crate::git(root).args(["config", "core.hooksPath", "hooks"]).status()?.success());
    assert_eq!(hook_faults(root), Vec::<String>::new());
    let elsewhere = tempfile::tempdir()?;
    put(elsewhere.path(), "pre-commit", "#!/bin/sh\r\nexec example\r\n")?;
    put(elsewhere.path(), "commit-msg", "#!/bin/sh\nexit 0\n")?;
    assert!(crate::git(root).args(["config", "core.hooksPath"]).arg(elsewhere.path()).status()?.success());
    assert_eq!(hook_faults(root), [idle("commit-msg")]);
    Ok(())
}

#[test]
fn attributes_kept_in_the_git_folder_are_a_fault_since_no_commit_shows_them() -> Tested {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "hooks/pre-commit", "#!/bin/sh\nexec example\n")?;
    assert!(crate::git(root).args(["config", "core.hooksPath", "hooks"]).status()?.success());
    assert_eq!(hook_faults(root), Vec::<String>::new());
    put(root, ".git/info/attributes", "*.toml -diff\n")?;
    let place = xtask::files::git_folder(root)?.display().to_string();
    assert_eq!(hook_faults(root), [format!("{place}/info/attributes {}", xtask::tools::ATTRIBUTED)]);
    std::fs::remove_file(root.join(".git/info/attributes"))?;
    assert_eq!(hook_faults(root), Vec::<String>::new());
    Ok(())
}

#[test]
fn the_whole_kit_is_asked_the_compiler_the_hooks_the_tools_and_every_library() -> Tested {
    use xtask::tools::{Library, Paired};
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let library = root.join("runtime.bin");
    std::fs::write(&library, b"an example runtime")?;
    let absent = Pinned { program: "cargo", arguments: &["--version"], version: "cargo 0.0.0", install: "rustup" };
    let here = Library { variable: "EXAMPLE_HERE", hashes: &["0000"], install: "unpack it" };
    let linux = Library { variable: "EXAMPLE_LINUX", hashes: &["0000"], install: "unpack it" };
    let named = |variable: &str| -> Option<OsString> {
        match variable {
            "EXAMPLE_HERE" => Some(library.clone().into_os_string()),
            "EXAMPLE_LINUX" => Some("/opt/example/runtime.bin".into()),
            _ => None,
        }
    };
    let home = Some(root.join("user"));
    put(root, "user/.cargo/config.toml", "[build]\nrustc = \"example\"\n")?;
    let kit =
        Kit { root, home, pinned: &[absent], libraries: &[Paired { here, linux }], host: "windows", named: &named };
    let found = kit_faults(&kit);
    let settings = root.join("user").join(".cargo").join("config.toml").display().to_string();
    let begun: Vec<Option<&str>> = found.iter().map(|fault| fault.split(' ').next()).collect();
    assert_eq!(
        begun,
        ["rust-toolchain.toml", "the", settings.as_str(), "cargo", "EXAMPLE_HERE", "EXAMPLE_LINUX"].map(Some)
    );
    assert!(found.get(4).is_some_and(|fault| fault.contains("is not the library the gate is pinned to")), "{found:?}");
    assert!(found.get(5).is_some_and(|fault| fault.contains("/opt/example/runtime.bin, which WSL does not see")));
    Ok(())
}

#[test]
fn the_step_of_the_tools_reports_through_the_gate() -> Tested {
    use xtask::steps::{Check, STEPS, Told};
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let step = STEPS.iter().find(|step| step.name == "tools").ok_or("the gate has a step for its tools")?;
    assert!(matches!(step.check, Check::Told(Told::Tools)));
    let expected = [toolchain_faults(root), hook_faults(root)].concat();
    assert_eq!(expected.len(), 2);
    let judged = crate::steps::passed(step, root);
    assert!(!judged.green);
    assert_eq!(judged.said.get(..2), Some(expected.as_slice()));
    Ok(())
}

#[test]
fn settings_of_the_users_own_cargo_that_change_what_is_built_are_named_and_others_are_not() -> Tested {
    use xtask::tools::{Outer, SWAYED, applying, cargo_home, settings_faults};
    let folder = tempfile::tempdir()?;
    let cargo = folder.path();
    let settings_faults = |home: &std::path::Path| settings_faults(&[home.to_path_buf()]);
    assert_eq!(settings_faults(cargo), Vec::<String>::new());
    let harmless = "[net]\nretry = 3\n[build]\njobs = 4\n[registries.harbor]\nindex = \"example\"\n[http]\n[term]\n\
                    [cache]\n[cargo-new]\n[credential-alias]\n[future-incompat-report]\n[registry]\n";
    put(cargo, "config.toml", harmless)?;
    assert_eq!(settings_faults(cargo), Vec::<String>::new());
    let outer = |home: &std::path::Path| {
        applying(&cargo.join("work/checkout"), &Outer { cargo_home: Some(home), main_checkout: None })
    };
    let above = outer(&cargo.join("home"));
    assert!(above.contains(&cargo.join("work/.cargo")) && above.contains(&cargo.join(".cargo")));
    assert!(above.contains(&cargo.join("home")) && !above.contains(&cargo.join("work/checkout/.cargo")));
    assert_eq!(
        applying(&cargo.join("work"), &Outer { cargo_home: Some(&cargo.join(".cargo")), main_checkout: None })
            .iter()
            .filter(|held| **held == cargo.join(".cargo"))
            .count(),
        1
    );
    let settings = "include = [\"other.toml\"]\n[build]\ntarget-dir = \"elsewhere\"\njobs = 4\n[profile.release]\nlto = \
                    false\n[env]\nCC = \"example\"\n[alias]\nvet = \"run\"\n";
    put(cargo, "config.toml", settings)?;
    put(cargo, "config", "source = 1\n")?;
    let (new, old) = (cargo.join("config.toml"), cargo.join("config"));
    let sets = |path: &std::path::Path, key: &str| format!("{} sets {key}, {SWAYED}", path.display());
    let expected = [
        sets(&new, "alias.vet"),
        sets(&new, "build.target-dir"),
        sets(&new, "env.CC"),
        sets(&new, "include"),
        sets(&new, "profile.release"),
        sets(&old, "source"),
    ];
    assert_eq!(settings_faults(cargo), expected);
    std::fs::remove_file(&old)?;
    put(cargo, "config.toml", "no settings")?;
    let why = "no settings".parse::<toml::Table>().err().map(|error| error.message().to_owned());
    assert_eq!(settings_faults(cargo), [format!("{} cannot be read: {}", new.display(), why.unwrap_or_default())]);
    let home = || Some(std::path::PathBuf::from("user"));
    assert_eq!(cargo_home(None, home()), Some(std::path::Path::new("user").join(".cargo")));
    assert_eq!(cargo_home(Some("named".into()), home()), Some("named".into()));
    assert_eq!(cargo_home(None, None), None);
    Ok(())
}

#[test]
fn the_users_cargo_may_not_be_told_to_stay_offline() -> Tested {
    use xtask::tools::{SWAYED, settings_faults};
    let folder = tempfile::tempdir()?;
    let cargo = folder.path();
    put(cargo, "config.toml", "[net]\noffline = true\nretry = 3\ngit-fetch-with-cli = true\n")?;
    let shown = cargo.join("config.toml").display().to_string();
    assert_eq!(settings_faults(&[cargo.to_path_buf()]), [format!("{shown} sets net.offline, {SWAYED}")]);
    put(cargo, "config.toml", "[net]\nretry = 3\n")?;
    assert_eq!(settings_faults(&[cargo.to_path_buf()]), Vec::<String>::new());
    Ok(())
}

#[test]
fn the_main_checkout_above_a_worktree_is_no_folder_whose_cargo_settings_apply() -> Tested {
    use xtask::tools::{Outer, applying, cargo_home};
    let folder = tempfile::tempdir()?;
    let main = folder.path().join("main");
    let worktree = main.join(".claude/worktrees/one");
    std::fs::create_dir_all(&worktree)?;
    let found = |main_checkout| applying(&worktree, &Outer { cargo_home: None, main_checkout });
    let own = main.join(".cargo");
    let between = main.join(".claude/.cargo");
    assert_eq!([&own, &between].map(|held| found(None).contains(held)), [true, true]);
    assert_eq!([&own, &between].map(|held| found(Some(main.as_path())).contains(held)), [false, true]);
    assert_eq!([&own, &between].map(|held| found(Some(folder.path())).contains(held)), [true, true]);
    let home = Some(std::path::PathBuf::from("/home/ada"));
    assert_eq!(cargo_home(Some("".into()), home.clone()), Some("/home/ada/.cargo".into()));
    assert_eq!(cargo_home(Some("/opt/cargo".into()), home.clone()), Some("/opt/cargo".into()));
    assert_eq!(cargo_home(None, home), Some("/home/ada/.cargo".into()));
    assert_eq!(cargo_home(None, None), None);
    Ok(())
}

#[test]
fn the_kit_asked_in_a_worktree_leaves_the_cargo_settings_of_its_main_checkout_aside() -> Tested {
    let folder = tempfile::tempdir()?;
    let main = folder.path().join("main");
    put(&main, "page.md", "one\n")?;
    crate::snapshot(&main)?;
    put(&main, ".cargo/config.toml", "[build]\nrustc = \"example\"\n")?;
    put(&main, ".claude/.cargo/config.toml", "[build]\nrustc = \"example\"\n")?;
    let added = ["worktree", "add", "--quiet", "--detach", ".claude/worktrees/one"];
    assert!(crate::git(&main).args(added).status()?.success());
    let (root, named) = (main.join(".claude").join("worktrees").join("one"), |_: &str| -> Option<OsString> { None });
    let found =
        kit_faults(&Kit { root: &root, home: None, pinned: &[], libraries: &[], host: "windows", named: &named });
    let swayed =
        found.iter().filter(|fault| fault.ends_with(tools::SWAYED)).filter_map(|fault| fault.split(" sets ").next());
    let between = main.join(".claude").join(".cargo").join("config.toml").display().to_string();
    assert_eq!(swayed.collect::<Vec<_>>(), [between.as_str()]);
    Ok(())
}

#[test]
fn a_hook_that_git_stores_as_no_program_is_named_since_git_on_linux_passes_over_it() -> Tested {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "hooks/pre-commit", "#!/bin/sh\nexec example\n")?;
    put(root, "hooks/commit-msg", "#!/bin/sh\nexec example message\n")?;
    assert!(crate::git(root).args(["config", "core.hooksPath", "hooks"]).status()?.success());
    assert_eq!(hook_faults(root), Vec::<String>::new());
    assert!(crate::git(root).args(["add", "hooks"]).status()?.success());
    assert!(
        crate::git(root)
            .args(["update-index", "--chmod=-x", "hooks/commit-msg", "hooks/pre-commit"])
            .status()?
            .success()
    );
    let plain = |name: &str| format!("hooks/{name} {}", xtask::tools::NOT_RUNNABLE);
    assert_eq!(hook_faults(root), [plain("commit-msg"), plain("pre-commit")]);
    assert!(crate::git(root).args(["update-index", "--chmod=+x", "hooks/commit-msg"]).status()?.success());
    assert_eq!(hook_faults(root), [plain("pre-commit")]);
    assert!(crate::git(root).args(["update-index", "--chmod=+x", "hooks/pre-commit"]).status()?.success());
    assert_eq!(hook_faults(root), Vec::<String>::new());
    Ok(())
}
