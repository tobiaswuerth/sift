use crate::texts::{readings, wide_readings};

const DRIVE_MARKS: [char; 2] = ['/', '\\'];
const USERS: &str = "/Users/";
const HOME: &str = "/home/";
const DRIVE_HOME: &str = ":/users/";
const NO_ROOT: &[char] = &['.', '~', '*', ')', '}', ']', '/', '$', '-'];
const LONGEST_ENDING: usize = 80;
const ESCAPES: &[char] = &['n', 't', 'r', '0'];
const QUOTED_ROOTS: &[&str] = &[":/", ":\\\\"];
const MOUNTS: &[&str] = &["/mnt/", "/cygdrive/"];
pub const TRACED: &str = "names a folder of a machine: write a relative path, a temporary folder or a made-up name \
                          without a drive or a home, or list the file with its reason in xtask/src/machines.rs";
pub const TRACED_WITHIN: &str =
    "is no text and names a home or a mounted drive of a machine: make it anew where none is named";
pub const UNTRACED: &str = "is listed in xtask/src/machines.rs and names no folder of a machine: remove the entry";

pub struct MadeUp {
    pub file: &'static str,
    pub reason: &'static str,
}

pub const MADE_UP: &[MadeUp] = &[
    MadeUp { file: "crates/cli/src/graphics.rs", reason: "where Windows itself lies when the system does not say" },
    MadeUp { file: "crates/serve/src/wire/tools.rs", reason: "the example answer an agent reads shows a whole path" },
    MadeUp { file: "crates/serve/tests/golden/tools.txt", reason: "the same example, as the door gives it out" },
    MadeUp { file: "xtask/tests/suite/commits.rs", reason: "made-up commits that hold the paths this check refuses" },
    MadeUp { file: "xtask/tests/suite/grounds.rs", reason: "made-up calls of a sub-agent, each with a whole path" },
    MadeUp { file: "xtask/tests/suite/guard.rs", reason: "made-up calls of a sub-agent, each with a whole path" },
    MadeUp { file: "xtask/tests/suite/guard_forms.rs", reason: "a made-up shell program named with its drive" },
    MadeUp { file: "xtask/tests/suite/leaks.rs", reason: "made-up programs that hold the paths this check refuses" },
    MadeUp { file: "xtask/tests/suite/linux.rs", reason: "a made-up folder as Windows and Linux spell it" },
    MadeUp { file: "xtask/tests/suite/machines.rs", reason: "made-up lines that this check refuses" },
    MadeUp { file: "xtask/tests/suite/plan.rs", reason: "a made-up git folder as Windows and Linux spell it" },
    MadeUp { file: "xtask/tests/suite/private.rs", reason: "made-up files and messages that hold such paths" },
    MadeUp { file: "xtask/tests/suite/reaches.rs", reason: "made-up sources that a ban of whole paths refuses" },
    MadeUp { file: "xtask/tests/suite/tools.rs", reason: "a made-up library that is not there" },
];

fn named(rest: &str) -> bool {
    rest.trim_start_matches('.').starts_with(|first: char| first.is_alphanumeric() || first == '_')
}

fn escaped(before: &str) -> bool {
    let head = before.strip_suffix(ESCAPES).unwrap_or_default();
    head.chars().rev().take_while(|letter| *letter == '\\').count() % 2 == 1
}

fn apart(before: &str) -> bool {
    !before.ends_with(char::is_alphanumeric)
}

fn lone(before: &str) -> bool {
    apart(before) || escaped(before)
}

fn drives(line: &str) -> bool {
    line.match_indices(':').any(|(at, _)| {
        let (before, rest) = line.split_at(at);
        let folder = rest.trim_start_matches(':').trim_start_matches(DRIVE_MARKS);
        let marked = rest.chars().nth(1).is_some_and(|mark| DRIVE_MARKS.contains(&mark));
        let letter = before.strip_suffix(|letter: char| letter.is_ascii_alphabetic());
        let doubled = QUOTED_ROOTS.iter().any(|root| rest.starts_with(root));
        marked && named(folder) && letter.is_some_and(|head| apart(head) || (doubled && escaped(head)))
    })
}

fn mounted(line: &str) -> bool {
    MOUNTS.iter().any(|mount| {
        line.match_indices(mount).any(|(at, _)| {
            let rest = line.get(at.saturating_add(mount.len())..).unwrap_or_default();
            let folder = rest.strip_prefix(|letter: char| letter.is_ascii_alphabetic());
            folder.and_then(|behind| behind.strip_prefix('/')).is_some_and(named)
        })
    })
}

fn shell_drives(line: &str) -> bool {
    line.match_indices('/').any(|(at, _)| {
        let (before, rest) = line.split_at(at);
        let folder = rest.strip_prefix('/').and_then(|rest| rest.strip_prefix(|letter| ('c'..='z').contains(&letter)));
        let alone = lone(before) && !before.ends_with(NO_ROOT);
        alone && folder.and_then(|behind| behind.strip_prefix('/')).is_some_and(named)
    })
}

fn homes(line: &str) -> bool {
    let behind = |mark: &str, at: usize| named(line.get(at.saturating_add(mark.len())..).unwrap_or_default());
    line.match_indices(USERS).any(|(at, _)| behind(USERS, at))
        || line.match_indices(HOME).any(|(at, _)| behind(HOME, at) && lone(line.split_at(at).0))
}

#[must_use]
pub fn traced(text: &str) -> Vec<usize> {
    (1_usize..)
        .zip(text.lines())
        .filter(|(_, line)| drives(line) || mounted(line) || shell_drives(line) || homes(line))
        .map(|(number, _)| number)
        .collect()
}

fn listed(path: &str) -> bool {
    MADE_UP.iter().any(|entry| entry.file == path)
}

fn spelled(text: &str) -> String {
    text.to_lowercase().replace('\\', "/").replace("//", "/")
}

fn behind<'t>(text: &'t str, mark: &str) -> Vec<&'t str> {
    text.match_indices(mark).filter_map(|(at, _)| text.get(at.saturating_add(mark.len())..)).collect()
}

fn ending(rest: &str) -> String {
    rest.chars().take_while(|letter| !letter.is_control()).take(LONGEST_ENDING).collect()
}

#[must_use]
pub fn endings(text: &[u8], folders: &[String]) -> Vec<String> {
    let homes = [USERS, HOME].map(spelled);
    let others: Vec<String> = folders.iter().map(|folder| spelled(folder)).collect();
    let mut found = Vec::new();
    for read in readings(text).iter().map(|read| spelled(read)) {
        let owned = homes.iter().flat_map(|mark| behind(&read, mark)).filter(|rest| named(rest));
        found.extend(owned.filter_map(|rest| rest.split_once('/')).map(|(_, rest)| ending(rest)));
        let foreign = others.iter().filter(|folder| !homes.iter().any(|mark| folder.contains(mark.as_str())));
        found.extend(foreign.flat_map(|folder| behind(&read, folder)).map(ending));
    }
    found
}

fn drive_home(text: &str) -> bool {
    let read = spelled(text);
    let parted = |head: &str| head.strip_suffix(ESCAPES).is_some_and(|before| before.ends_with('/'));
    let rooted = |at: usize| {
        let letter = read.split_at(at).0.strip_suffix(|letter: char| letter.is_ascii_alphabetic());
        letter.is_some_and(|head| apart(head) || parted(head))
    };
    read.match_indices(DRIVE_HOME)
        .any(|(at, mark)| rooted(at) && named(read.get(at.saturating_add(mark.len())..).unwrap_or_default()))
}

fn named_within(bytes: &[u8]) -> bool {
    !endings(bytes, &[]).is_empty()
        || readings(bytes).iter().any(|read| drive_home(read) || mounted(read))
        || wide_readings(bytes).iter().any(|read| !traced(read).is_empty())
}

#[must_use]
pub fn names_machine(path: &str, text: &[u8]) -> bool {
    let named = if text.contains(&0) { named_within(text) } else { !traced(&String::from_utf8_lossy(text)).is_empty() };
    named && !listed(path)
}

#[must_use]
pub fn traces(path: &str, bytes: &[u8]) -> Vec<String> {
    if bytes.contains(&0) {
        return if named_within(bytes) { vec![format!("{path} {TRACED_WITHIN}")] } else { Vec::new() };
    }
    let lines = traced(&String::from_utf8_lossy(bytes));
    if listed(path) {
        return if lines.is_empty() { vec![format!("{path} {UNTRACED}")] } else { Vec::new() };
    }
    lines.into_iter().map(|number| format!("{path}:{number}: {TRACED}")).collect()
}
