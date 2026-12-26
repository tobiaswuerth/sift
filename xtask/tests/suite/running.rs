use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::commands::{FAILURE, USAGE, run, spoken};
use xtask::processes::Run;
use xtask::seal;
use xtask::steps::{Check, Gate, Step, Told};

use crate::{Heard, Tested, Ticking, fail, failure, heard, pass, put};

const VERSION: Run = Run { program: "cargo", arguments: &["--version"], environment: &[], packages: &[] };
const UNKNOWN: Run =
    Run { program: "cargo", arguments: &["no-such-subcommand-for-the-gate"], environment: &[], packages: &[] };

fn arguments(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

pub(crate) fn ran(words: &[&str], root: &Path, steps: &[Step]) -> Heard {
    let plan = Gate { full: steps, bar: steps, clock: &Ticking::started() };
    heard(|say| run(&arguments(words), root, &plan, say))
}

#[test]
fn the_gate_runs_the_steps_named_in_the_order_of_the_list_and_fails_when_one_fails() -> Tested {
    let folder = tempdir()?;
    let steps = [
        Step { name: "passes", check: Check::Command(VERSION) },
        Step { name: "fails", check: Check::Command(UNKNOWN) },
        Step { name: "also", check: Check::Command(VERSION) },
    ];
    assert_eq!(ran(&["gate", "passes"], folder.path(), &steps), pass(&["pass passes"]));
    assert_eq!(ran(&["gate", "also", "passes"], folder.path(), &steps), pass(&["pass passes", "pass also"]));
    assert_eq!(ran(&["gate", "fails"], folder.path(), &steps), fail(&["FAIL fails"]));
    let all = ran(&["gate"], folder.path(), &steps);
    assert_eq!(all, fail(&["pass passes", "FAIL fails", "pass also", "the steps that failed: fails"]));
    Ok(())
}

#[test]
fn an_unknown_step_a_missing_step_list_or_an_unknown_command_prints_the_usage() -> Tested {
    let folder = tempdir()?;
    let steps = [Step { name: "passes", check: Check::Command(VERSION) }];
    let usage = fail(&[USAGE]);
    for words in
        [&[][..], &["other"], &["other", "passes"], &["adopt"], &["attest", "one"], &["debt", "more"], &["bar", "more"]]
    {
        assert_eq!(ran(words, folder.path(), &steps), usage, "{words:?}");
    }
    assert_eq!(ran(&["gate"], folder.path(), &[]), usage);
    Ok(())
}

#[test]
fn a_step_that_does_not_exist_is_named_and_nothing_runs_not_even_the_right_ones_beside_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let make = Run::plain("cargo", &["new", "--lib", "--vcs", "none", "--quiet", "traced"]);
    let steps =
        [Step { name: "makes", check: Check::Command(make) }, Step { name: "passes", check: Check::Command(VERSION) }];
    let unnamed =
        |name: &str| format!("`{name}` is no step of the gate, so nothing was run: name one of makes, passes");
    assert_eq!(ran(&["gate", "makes", "pases"], root, &steps), fail(&[&unnamed("pases")]));
    assert_eq!(ran(&["gate", "mkes", "passes", "gate"], root, &steps), fail(&[&unnamed("mkes"), &unnamed("gate")]));
    assert!(!root.join("traced").exists());
    assert_eq!(ran(&["gate", "makes", "passes"], root, &steps), pass(&["pass makes", "pass passes"]));
    assert!(root.join("traced").is_dir());
    Ok(())
}

fn barred(check: fn() -> Check) -> Vec<Step> {
    ["format", "sealed", "dependencies", "unused", "secrets"].iter().map(|name| Step { name, check: check() }).collect()
}

#[test]
fn the_bar_runs_its_steps_once_and_stamps_the_tree() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    seal::seal(root)?;
    let steps = barred(|| Check::Told(Told::Sealed));
    let passed = pass(&["pass format", "pass sealed", "pass dependencies", "pass unused", "pass secrets"]);
    assert_eq!(ran(&["bar"], root, &steps), passed);
    let again = pass(&["pass dependencies", "pass bar: this tree passed it already"]);
    assert_eq!(ran(&["bar"], root, &steps), again);
    put(root, "docs/page.md", "a change")?;
    assert_eq!(ran(&["bar"], root, &steps), passed);
    assert_eq!(ran(&["bar"], root, &steps), again);
    Ok(())
}

#[test]
fn a_failing_bar_is_not_stamped_and_runs_again() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    let steps = barred(|| Check::Told(Told::Sealed));
    let failed = fail(&[
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL format",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL sealed",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL dependencies",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL unused",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL secrets",
        "the steps that failed: format, sealed, dependencies, unused, secrets",
    ]);
    assert_eq!(ran(&["bar"], root, &steps), failed);
    assert_eq!(ran(&["bar"], root, &steps), failed);
    assert!(!root.join(".git/sift-stamp").exists());
    Ok(())
}

#[test]
fn a_bar_that_passed_but_could_not_be_stamped_still_passes_and_says_so() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    let root = folder.path();
    let blocking = root.join(".git/sift-stamp.writing");
    fs::create_dir(&blocking)?;
    let steps = [
        Step { name: "format", check: Check::Command(VERSION) },
        Step { name: "sealed", check: Check::Told(Told::Sealed) },
        Step { name: "dependencies", check: Check::Command(VERSION) },
        Step { name: "unused", check: Check::Command(VERSION) },
        Step { name: "secrets", check: Check::Command(VERSION) },
    ];
    let why = failure(fs::File::create(&blocking));
    let said = format!("the pass could not be stamped: {why}");
    let result = ran(&["bar"], root, &steps);
    assert!(result.green);
    assert_eq!(result.said.last().map(String::as_str), Some(said.as_str()));
    Ok(())
}

#[test]
fn the_seal_command_writes_the_seal_and_names_a_failure() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    let sealed = ran(&["seal"], root, &[]);
    assert!(sealed.green);
    assert!(sealed.said.first().is_some_and(|said| said.starts_with("sealed; the guard runs from ")));
    assert_eq!(sealed.said.len(), 1);
    let placed = root.join(if cfg!(windows) { ".git/sift-guard/xtask.exe" } else { ".git/sift-guard/xtask" });
    assert_eq!(fs::read(&placed)?, fs::read(std::env::current_exe()?)?);
    assert_eq!(fs::read_to_string(root.join(seal::SEAL))?, format!("{} AGENTS.md\n", seal::hashed(b"a")));
    fs::remove_dir_all(root.join("proof"))?;
    put(root, "proof", "a file")?;
    let why = failure(fs::create_dir_all(root.join("proof")));
    assert_eq!(ran(&["seal"], root, &[]), fail(&[format!("the seal could not be written: {why}").as_str()]));
    Ok(())
}

#[test]
fn the_ledger_commands_reach_the_proof_module() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/src/lib.rs", "fn alpha() {}\n")?;
    put(root, "xtask/src/lib.rs", "")?;
    crate::aged(&root.join("xtask/src/lib.rs"))?;
    let unadopted = "crates/one has no ledger: where it had one, the reviewer restores its file under proof/ledger/ from git, and where it is new, adopts it with `cargo xtask adopt PACKAGE`";
    assert_eq!(ran(&["debt"], root, &[]), pass(&[unadopted]));
    assert_eq!(ran(&["adopt", "crates/one"], root, &[]), pass(&["crates/one: 1 functions adopted as inherited"]));
    let owing = "crates/one: mutants are owed by 0 functions that are new or changed and 1 inherited ones, an attack by \
                 0 and 1";
    assert_eq!(ran(&["debt"], root, &[]), pass(&[owing]));
    assert_eq!(
        ran(&["prove", "crates/other"], root, &[]),
        fail(&["crates/other has no functions here: name a package by its folder, as crates/core or xtask"])
    );
    assert_eq!(ran(&["attest", "crates/one", "a model"], root, &[]), fail(&[xtask::commands::USAGE]));
    crate::snapshot(root)?;
    assert_eq!(ran(&["attest", "crates/one", "a model", "HEAD"], root, &[]), pass(&[]));
    let attacked = "crates/one: mutants are owed by 0 functions that are new or changed and 1 inherited ones, an attack \
                    by 0 and 0";
    assert_eq!(ran(&["debt"], root, &[]), pass(&[attacked]));
    Ok(())
}

#[test]
fn the_api_and_sign_commands_record_what_they_name_and_report_why_they_cannot() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/src/lib.rs", "pub fn open() {}")?;
    put(root, "crates/one/tests/suite/main.rs", "#[test]\nfn holds() { assert_eq!(1, 1); }")?;
    put(root, "xtask/src/lib.rs", "")?;
    assert_eq!(ran(&["api"], root, &[]), pass(&["1 public interfaces recorded"]));
    assert_eq!(ran(&["sign"], root, &[]), pass(&["1 expectations recorded"]));
    put(root, "crates/one/src/broken.rs", "fn (")?;
    let broken = ran(&["api"], root, &[]);
    assert!(!broken.green);
    assert_eq!(broken.said.len(), 1);
    let empty = tempdir()?;
    let unread = format!(
        "the sources under {} cannot be read: {}",
        empty.path().display(),
        failure(xtask::sources::read(empty.path()))
    );
    assert_eq!(ran(&["sign"], empty.path(), &[]), fail(&[unread.as_str()]));
    let blocked = tempdir()?;
    put(blocked.path(), "crates/one/src/lib.rs", "pub fn open() {}")?;
    put(blocked.path(), "xtask/src/lib.rs", "")?;
    put(blocked.path(), "proof", "a file where the folder should be")?;
    let why = failure(fs::create_dir_all(blocked.path().join("proof/api")));
    assert_eq!(
        ran(&["api"], blocked.path(), &[]),
        fail(&[format!("public interfaces cannot be written: {why}").as_str()])
    );
    Ok(())
}

#[test]
fn a_command_that_records_refuses_while_another_records_in_the_same_checkout() -> Tested {
    use xtask::recording::RECORDING_ELSEWHERE;
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/src/lib.rs", "fn alpha() {}\n")?;
    put(root, "xtask/src/lib.rs", "")?;
    crate::aged(&root.join("xtask/src/lib.rs"))?;
    crate::snapshot(root)?;
    put(root, "target/recording.lock", "")?;
    let lock = xtask::holds::whole(&root.join("target/recording.lock"))?.ok_or("nobody else holds the lock")?;
    let commands: [&[&str]; 5] =
        [&["seal"], &["api"], &["sign"], &["adopt", "crates/one"], &["attest", "crates/one", "a model", "HEAD"]];
    for words in commands {
        assert_eq!(ran(words, root, &[]), fail(&[RECORDING_ELSEWHERE]), "{words:?}");
    }
    assert!(!root.join("proof").exists());
    drop(lock);
    for words in commands {
        assert!(ran(words, root, &[]).green, "{words:?}");
    }
    Ok(())
}

#[test]
fn a_command_that_cannot_hold_the_checkout_records_nothing_and_says_why() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "target", "a file where the folder should be")?;
    let why = failure(fs::create_dir_all(root.join("target")));
    let said = format!("the checkout cannot be held for recording: {why}");
    assert_eq!(ran(&["api"], root, &[]), fail(&[said.as_str()]));
    assert!(!root.join("proof").exists());
    Ok(())
}

#[test]
fn the_exit_of_the_program_follows_the_command_and_the_guard_reads_its_call_from_input() -> Tested {
    use xtask::commands::{FAILURE, SUCCESS, exit, guarded};
    use xtask::guard::{Answer, GATE_FILE, UNREAD};
    let folder = tempdir()?;
    let root = folder.path();
    fs::create_dir(root.join(".git"))?;
    let call = r#"{"agent_id":"a","tool_name":"Write","tool_input":{"file_path":"xtask/src/a.rs"}}"#;
    let held = Answer::Refused(format!("xtask/src/a.rs: xtask: {GATE_FILE}"));
    assert_eq!(guarded(root, &mut call.as_bytes()), held);
    assert_eq!(guarded(root, &mut &b"{}"[..]), Answer::Passed);
    assert_eq!(guarded(root, &mut [0xff_u8, 0xfe].as_slice()), Answer::Refused(UNREAD.to_owned()));
    assert_eq!(exit(&["other".to_owned()], root, &mut &b""[..], &mut |_| {}), FAILURE);
    let pushed = ["pushed", "origin", "https://example.org/one.git"].map(str::to_owned);
    let mut heard = Vec::new();
    assert_eq!(exit(&pushed, root, &mut &b""[..], &mut |text| heard.push(text.to_owned())), SUCCESS);
    assert_eq!(exit(&pushed, root, &mut &b"one two"[..], &mut |text| heard.push(text.to_owned())), FAILURE);
    assert_eq!(exit(&pushed, root, &mut [0xff_u8, 0xfe].as_slice(), &mut |text| heard.push(text.to_owned())), FAILURE);
    let unread = failure(std::io::Read::read_to_string(&mut [0xff_u8, 0xfe].as_slice(), &mut String::new()));
    let unheard = xtask::pushes::UNHEARD_PUSH;
    assert_eq!(heard, [unheard.to_owned(), format!("{unheard}: {unread}")]);
    let mut misnamed = Vec::new();
    for words in [&pushed[..1], &pushed[..2]] {
        assert_eq!(exit(words, root, &mut &b""[..], &mut |text| misnamed.push(text.to_owned())), FAILURE);
    }
    let three = ["pulled", "origin", "one"].map(str::to_owned);
    assert_eq!(exit(&three, root, &mut &b""[..], &mut |text| misnamed.push(text.to_owned())), FAILURE);
    assert_eq!(misnamed, [xtask::commands::USAGE; 3]);
    assert_eq!(exit(&["gate".to_owned(), "format".to_owned()], root, &mut &b""[..], &mut |_| {}), FAILURE);
    Ok(())
}

#[test]
fn the_message_command_reads_the_commit_message_for_private_words() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "message.txt", "Thanks to Hidden Name")?;
    put(root, "plain.txt", "A plain message")?;
    let listed = "of the git folder's info/private: remove it";
    let message = root.join("message.txt").to_string_lossy().into_owned();
    let named = format!("the commit message holds private word 1 {listed}");
    let said = std::iter::once(named).chain(crate::private::unscanned()).collect();
    assert_eq!(ran(&["message", &message], root, &[]), Heard { green: false, said });
    let plain = root.join("plain.txt").to_string_lossy().into_owned();
    let unscanned = crate::private::unscanned();
    let expected = Heard { green: unscanned.is_none(), said: unscanned.into_iter().collect() };
    assert_eq!(ran(&["message", &plain], root, &[]), expected);
    let missing = root.join("missing.txt");
    let why = failure(fs::read_to_string(&missing));
    let shown = missing.to_string_lossy().into_owned();
    assert_eq!(
        ran(&["message", &shown], root, &[]),
        fail(&[format!("the commit message {shown} cannot be read: {why}").as_str()])
    );
    Ok(())
}

struct ClosedOutput;

impl std::io::Write for ClosedOutput {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("the output is closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_command_that_succeeds_fails_when_what_it_says_cannot_be_written() -> Tested {
    use xtask::commands::{FAILURE, Outputs, SUCCESS, handed, spoken};
    use xtask::guard::Answer;
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/src/lib.rs", "pub fn f() {}")?;
    put(root, "xtask/src/lib.rs", "pub fn g() {}")?;
    crate::aged(&root.join("xtask/src/lib.rs"))?;
    let debt = arguments(&["debt"]);
    let mut written = Vec::new();
    assert_eq!(spoken(&debt, root, &mut &b""[..], &mut written), SUCCESS);
    assert!(String::from_utf8_lossy(&written).starts_with("crates/one "));
    assert_eq!(spoken(&debt, root, &mut &b""[..], &mut ClosedOutput), FAILURE);
    let closed = |answer: Answer| handed(answer, &mut Outputs { said: &mut ClosedOutput, answered: &mut ClosedOutput });
    assert_eq!(closed(Answer::Passed), SUCCESS);
    assert_eq!(closed(Answer::Refused("no".to_owned())), xtask::guard::BLOCKED);
    assert_eq!(closed(Answer::Told("{}".to_owned())), FAILURE);
    Ok(())
}

#[test]
fn a_gate_tool_older_than_its_sources_runs_no_command_but_the_guard() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "xtask/src/lib.rs", "")?;
    let asked = |words: &[&str]| {
        let mut said = Vec::new();
        let code = spoken(&arguments(words), root, &mut &b""[..], &mut said);
        (code, String::from_utf8_lossy(&said).into_owned())
    };
    let outdated = format!("xtask/src/lib.rs {}\n", xtask::posted::OUTDATED);
    for words in [&["bar"][..], &["gate", "format"], &["pushed"], &["seal"], &["no such command"]] {
        assert_eq!(asked(words), (FAILURE, outdated.clone()), "{words:?}");
    }
    crate::aged(&root.join("xtask/src/lib.rs"))?;
    assert_eq!(asked(&["no such command"]), (FAILURE, format!("{USAGE}\n")));
    Ok(())
}

#[test]
fn the_message_command_reads_a_message_up_to_the_line_at_which_git_cuts_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    let scissors = "# ------------------------ >8 ------------------------";
    let below = format!("A title\n\n{scissors}\n# Do not modify or remove the line above.\n+by Hidden Name\n");
    put(root, "cut.txt", &below)?;
    put(root, "alike.txt", &format!("A title\n\n{scissors} and more\nby Hidden Name\n"))?;
    let path = |name: &str| root.join(name).to_string_lossy().into_owned();
    let unscanned = crate::private::unscanned();
    let plain = Heard { green: unscanned.is_none(), said: unscanned.clone().into_iter().collect() };
    assert_eq!(ran(&["message", &path("cut.txt")], root, &[]), plain);
    let named = "the commit message holds private word 1 of the git folder's info/private: remove it".to_owned();
    let said = std::iter::once(named).chain(unscanned).collect();
    assert_eq!(ran(&["message", &path("alike.txt")], root, &[]), Heard { green: false, said });
    Ok(())
}
