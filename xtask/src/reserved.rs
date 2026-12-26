use crate::children::REPOSITORY_NAMING;
use crate::signs::Tongue;

const PROGRAM_ENDINGS: &[&str] = &[".exe", ".cmd", ".bat"];
pub const HELD_PROGRAMS: &[&str] = &["git", "cargo", "xtask", "gh"];
const GIT_DASHED: &str = "git-";
const GIT_REDIRECTING: &[&str] = &[
    "GIT_ALLOW_PROTOCOL",
    "GIT_ASKPASS",
    "GIT_ATTR_SOURCE",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    "GIT_EDITOR",
    "GIT_EXEC_PATH",
    "GIT_NAMESPACE",
    GIT_PAGER,
    "GIT_PROXY_COMMAND",
    "GIT_REFERENCE_BACKEND",
    "GIT_REF_STORAGE_FORMAT",
    "GIT_SEQUENCE_EDITOR",
    "GIT_TEMPLATE_DIR",
];
const GIT_FAMILIES: &[&str] = &["GIT_CONFIG", "GIT_EXTERNAL_DIFF", "GIT_REDIRECT_", "GIT_SSH", "GIT_TRACE"];
const GIT_PAGER: &str = "GIT_PAGER";
const HARMLESS_PAGERS: &[&str] = &["", "cat"];
const ENVIRONMENTS: &[&str] = &["$env:", "env:"];
pub const GIT_ENVIRONMENT: &str = "git environment";
const GIT_FOLDER_OPTION: &str = "-C";
const GIT_REFUSED_OPTIONS: &[&str] = &["-c", "--config-env", "--git-dir", "--work-tree", "--namespace", "--exec-path"];
const GIT_WRITING_OPTIONS: &[&str] = &["--output", "--ext-diff", "--open-files-in-pager", "--refresh"];
const GREP_PAGER: &str = "-O";
const GREP_VALUED: &[char] = &['e', 'f', 'm', 'A', 'B', 'C'];
const GIT_READING: &[&str] = &[
    "status",
    "diff",
    "log",
    "show",
    "blame",
    "annotate",
    "grep",
    "ls-files",
    "ls-remote",
    "ls-tree",
    "rev-parse",
    "rev-list",
    "cat-file",
    "check-attr",
    "check-ignore",
    "check-ref-format",
    "cherry",
    "count-objects",
    "describe",
    "diff-files",
    "diff-index",
    "diff-tree",
    "for-each-ref",
    "help",
    "merge-base",
    "name-rev",
    "range-diff",
    "shortlog",
    "show-branch",
    "show-ref",
    "var",
    "version",
    "whatchanged",
];
const SCOPES: &[&str] =
    &["--global", "--local", "--system", "--worktree", "--show-origin", "--show-scope", "--name-only", "-z", "--null"];
const LISTING_OPTIONS: &[&str] =
    &["--list", "-l", "--contains", "--no-contains", "--merged", "--no-merged", "--points-at", "--show-current"];
const SHAPING_OPTIONS: &[&str] = &[
    "-a",
    "-r",
    "-v",
    "-vv",
    "-av",
    "-avv",
    "-rv",
    "--all",
    "--remotes",
    "--verbose",
    "--format",
    "--sort",
    "--color",
    "--no-color",
    "--column",
    "--no-column",
    "--no-abbrev",
];

struct ReadingForm {
    command: &'static str,
    bare: bool,
    words: &'static [&'static str],
}

const READING_FORMS: &[ReadingForm] = &[
    ReadingForm {
        command: "config",
        bare: false,
        words: &["--get", "--get-all", "--get-regexp", "--get-urlmatch", "--list", "-l", "get", "list"],
    },
    ReadingForm { command: "notes", bare: true, words: &["list", "show"] },
    ReadingForm { command: "reflog", bare: true, words: &["show", "list", "exists"] },
    ReadingForm { command: "remote", bare: true, words: &["show", "get-url"] },
    ReadingForm { command: "stash", bare: false, words: &["list", "show"] },
    ReadingForm { command: "submodule", bare: true, words: &["status", "summary"] },
    ReadingForm { command: "worktree", bare: false, words: &["list"] },
];

const GH_VALUED: &[&str] = &["-R", "--repo", "-X", "--method"];
const GH_READING: &[ReadingForm] = &[
    ReadingForm { command: "issue", bare: true, words: &["list", "status", "view"] },
    ReadingForm { command: "label", bare: true, words: &["list"] },
    ReadingForm { command: "pr", bare: true, words: &["checks", "diff", "list", "status", "view"] },
    ReadingForm { command: "release", bare: true, words: &["list", "view"] },
    ReadingForm { command: "repo", bare: true, words: &["list", "view"] },
    ReadingForm { command: "run", bare: true, words: &["list", "view", "watch"] },
    ReadingForm { command: "search", bare: true, words: &["code", "commits", "issues", "prs", "repos"] },
    ReadingForm { command: "workflow", bare: true, words: &["list", "view"] },
];
const GH_CALL: &str = "api";
const GH_SENDING: &[&str] = &["--method", "--raw-field", "--field", "--input"];
const GH_SENDING_LETTERS: &[char] = &['X', 'f', 'F'];
const GH_SWITCH: char = 'i';
const GH_OVERRIDE: &str = "method-override";
const GH_ALWAYS: &[&str] = &["help", "status", "version"];

const CARGO_VALUED: &[&str] = &[
    "-p",
    "--package",
    "--bin",
    "--example",
    "-F",
    "--features",
    "--target",
    "--target-dir",
    "--profile",
    "-j",
    "--jobs",
    "--manifest-path",
    "--config",
    "-Z",
    "-C",
    "--message-format",
    "--color",
    "--lockfile-path",
    "--store-path",
    "--output-format",
    "--cache-dir",
];
const CARGO_SETTING: &str = "--config";
const ALIAS: &str = "alias";
const VETTING: &str = "vet";
const VET_READING: &[&str] = &["check", "suggest", "diff", "inspect", "explain-audit", "dump-graph", "help"];
const LINES: &str = "-n";
const VALUED_SHAPING: &[&str] = &["--sort", "--format"];
const CARGO_RUNS: &[&str] = &["run", "r"];
const GATE_TOOL: &str = "xtask";
const RESERVED_XTASK: &[&str] = &["seal", "api", "sign", "attest", "adopt", "prove", "mutants"];
const GATE_COMMAND: &str = "gate";
pub const UNKNOWN_WORD: &str = "-\u{fffd}";
const UNNAMED_STEPS: &str = "or with no step named, which runs them too (name the steps you want)";
const LEDGER_STEPS: &[&str] = &["mutants", "linux"];
const REFLOG: &str = "reflog";
const REFLOG_WRITING: &[&str] = &["expire", "delete", "drop", "write"];
const GH_METHODS: &[&str] = &["-X", "--method"];
const GH_ASKING: &str = "GET";
const GH_BODY: &str = "--input";

#[must_use]
pub fn named(word: &str) -> String {
    let written = word.to_lowercase().replace('\\', "/");
    let name = written.rsplit('/').next().unwrap_or_default();
    PROGRAM_ENDINGS.iter().find_map(|ending| name.strip_suffix(ending)).unwrap_or(name).to_owned()
}

fn optioned(word: &str) -> &str {
    word.split_once('=').map_or(word, |(option, _)| option)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GitWords {
    Leading,
    OfSetter,
}

fn sways_git(written: &str, value: &str, tongue: Tongue) -> bool {
    let name = written.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').next();
    let name = name.unwrap_or_default();
    let name = if tongue == Tongue::PowerShell { name.to_ascii_uppercase() } else { name.to_owned() };
    let known = REPOSITORY_NAMING.iter().chain(GIT_REDIRECTING).any(|one| *one == name)
        || GIT_FAMILIES.iter().any(|lead| name.starts_with(lead));
    let harmless = name == GIT_PAGER && HARMLESS_PAGERS.iter().any(|pager| value.eq_ignore_ascii_case(pager));
    known && !harmless
}

#[must_use]
pub fn git_set(words: &[String], read_as: GitWords, tongue: Tongue) -> bool {
    let named = read_as == GitWords::OfSetter;
    (0..words.len()).any(|at| {
        let later = |step: usize| words.get(at.saturating_add(step)).map_or_default(String::as_str);
        let word = later(0);
        let begins = |lead: &&&str| word.get(..lead.len()).is_some_and(|start| start.eq_ignore_ascii_case(lead));
        let lead = ENVIRONMENTS.iter().find(begins);
        let bare = lead.and_then(|lead| word.get(lead.len()..)).unwrap_or(word);
        match bare.split_once('=') {
            Some((name, value)) => sways_git(name, value, tongue),
            None if lead.is_some() && later(1) == "=" => sways_git(bare, later(2), tongue),
            None => named && sways_git(bare, later(1), tongue),
        }
    })
}

fn reads_form(forms: &[ReadingForm], command: &str, arguments: &[String]) -> bool {
    let Some(form) = forms.iter().find(|form| form.command == command) else { return false };
    let passed = |word: &&String| if form.bare { word.starts_with('-') } else { SCOPES.contains(&word.as_str()) };
    let first = arguments.iter().find(|word| !passed(word));
    first.map_or(form.bare, |word| form.words.contains(&word.as_str()))
}

fn lists(arguments: &[String]) -> bool {
    let counted =
        |word: &str| word.strip_prefix(LINES).is_some_and(|count| count.chars().all(|digit| digit.is_ascii_digit()));
    let mut shaping = true;
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if LISTING_OPTIONS.contains(&optioned(word)) || counted(word) {
            return true;
        }
        shaping &= SHAPING_OPTIONS.contains(&optioned(word));
        if VALUED_SHAPING.contains(&word.as_str()) {
            let _value = words.next();
        }
    }
    shaping
}

fn asks_one_setting(arguments: &[String]) -> bool {
    let asked: Vec<&String> = arguments.iter().filter(|word| !SCOPES.contains(&word.as_str())).collect();
    matches!(asked[..], [key] if key.contains('.') && !key.starts_with('-'))
}

fn writing_option(command: &str, arguments: &[String]) -> Option<&'static str> {
    arguments.iter().take_while(|word| *word != "--").find_map(|word| {
        if word.starts_with("--") {
            return GIT_WRITING_OPTIONS.iter().find(|option| option.starts_with(optioned(word))).copied();
        }
        let mut letters = word.strip_prefix('-')?.chars().take_while(|letter| !GREP_VALUED.contains(letter));
        (command == "grep" && letters.any(|letter| letter == 'O')).then_some(GREP_PAGER)
    })
}

fn git_command(command: &str, arguments: &[String]) -> Option<String> {
    let command = command.to_lowercase();
    let reads = GIT_READING.contains(&command.as_str())
        || reads_form(READING_FORMS, &command, arguments)
        || (command == REFLOG && !arguments.iter().any(|word| REFLOG_WRITING.contains(&word.as_str())))
        || (matches!(command.as_str(), "branch" | "tag") && lists(arguments))
        || (command == "config" && asks_one_setting(arguments));
    if !reads {
        return Some(format!("git {command}"));
    }
    writing_option(&command, arguments).map(|option| format!("git {option}"))
}

fn git(arguments: &[String]) -> Option<String> {
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if word == GIT_FOLDER_OPTION {
            let _folder = words.next();
        } else if GIT_REFUSED_OPTIONS.contains(&optioned(word)) {
            return Some(format!("git {}", optioned(word)));
        } else if !word.starts_with('-') {
            return git_command(word, words.as_slice());
        }
    }
    None
}

#[must_use]
pub fn unvalued<'word>(words: &'word [String], valued: &[&str]) -> Vec<&'word String> {
    let mut found = Vec::new();
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        if valued.contains(&word.as_str()) {
            let _value = rest.next();
        } else if !word.starts_with(['-', '+']) {
            found.push(word);
        }
    }
    found
}

fn tool(words: &[&String], said: &[String]) -> Option<String> {
    let command = words.first()?.to_lowercase();
    let steps = words.get(1..).unwrap_or_default();
    let unread = said.iter().skip_while(|word| *word != GATE_COMMAND).any(|word| word == UNKNOWN_WORD);
    let records = (steps.is_empty() && !unread) || steps.iter().any(|step| LEDGER_STEPS.contains(&step.as_str()));
    if command == GATE_COMMAND && records {
        let recording = LEDGER_STEPS.join(" or ");
        return Some(format!("{GATE_TOOL} {GATE_COMMAND} with {recording}, {UNNAMED_STEPS}"));
    }
    RESERVED_XTASK.contains(&command.as_str()).then(|| format!("{GATE_TOOL} {command}"))
}

fn aliased(arguments: &[String]) -> bool {
    let mut words = arguments.iter();
    let mut found = false;
    while let Some(word) = words.next() {
        let joined = word.strip_prefix(CARGO_SETTING).map(|value| value.trim_start_matches('='));
        let value = if joined == Some("") { words.next().map(String::as_str) } else { joined };
        found |= value.is_some_and(|value| value.to_lowercase().contains(ALIAS));
    }
    found
}

fn cargo(arguments: &[String]) -> Option<String> {
    if aliased(arguments) {
        return Some(format!("cargo {CARGO_SETTING} with an alias"));
    }
    let plain = unvalued(arguments, CARGO_VALUED);
    let (verb, rest) = plain.split_first()?;
    if *verb == GATE_TOOL {
        return tool(rest, arguments);
    }
    if *verb == VETTING {
        let writes = rest.first().filter(|word| !VET_READING.contains(&word.as_str()));
        return writes.map(|word| format!("cargo {VETTING} {word}"));
    }
    let handed = arguments.iter().skip_while(|word| *word != "--").skip(1).collect::<Vec<_>>();
    CARGO_RUNS
        .contains(&verb.as_str())
        .then(|| tool(if handed.is_empty() { rest } else { &handed }, arguments))
        .flatten()
}

fn sends(word: &str) -> bool {
    let letters = word.strip_prefix('-').unwrap_or_default().trim_start_matches(GH_SWITCH);
    letters.starts_with(GH_SENDING_LETTERS)
        || GH_SENDING.contains(&optioned(word))
        || word.to_lowercase().contains(GH_OVERRIDE)
}

fn methods(arguments: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let cluster = word.strip_prefix('-').filter(|_| !word.starts_with("--")).unwrap_or_default();
        let short = cluster.trim_start_matches(GH_SWITCH).strip_prefix('X');
        let joined = word.strip_prefix("--method=").or(short).filter(|method| !method.is_empty());
        match joined {
            Some(method) => found.push(method.to_owned()),
            None if short.is_some() || GH_METHODS.contains(&word.as_str()) => found.extend(words.next().cloned()),
            None => {}
        }
    }
    found
}

fn asks_only(arguments: &[String]) -> bool {
    let methods = methods(arguments);
    let forced = |word: &String| word.to_lowercase().contains(GH_OVERRIDE) || optioned(word) == GH_BODY;
    if arguments.iter().any(forced) || methods.iter().any(|method| !method.eq_ignore_ascii_case(GH_ASKING)) {
        return false;
    }
    !methods.is_empty() || !arguments.iter().any(|word| sends(word))
}

fn gh(arguments: &[String]) -> Option<String> {
    let plain = unvalued(arguments, GH_VALUED);
    let (group, rest) = plain.split_first()?;
    if *group == GH_CALL {
        return (!asks_only(arguments)).then(|| format!("gh {GH_CALL}"));
    }
    let words: Vec<String> = rest.iter().take(1).map(|word| (*word).clone()).collect();
    let reads = GH_ALWAYS.contains(&group.as_str()) || reads_form(GH_READING, group, &words);
    (!reads).then(|| ["gh".to_owned(), (*group).clone()].into_iter().chain(words).collect::<Vec<_>>().join(" "))
}

#[must_use]
pub fn reserved(name: &str, arguments: &[String]) -> Option<String> {
    match name {
        "git" => git(arguments),
        "cargo" => cargo(arguments),
        GATE_TOOL => tool(&unvalued(arguments, &[]), arguments),
        "gh" => gh(arguments),
        _ => name
            .strip_prefix(GIT_DASHED)
            .filter(|command| !command.contains('.'))
            .and_then(|command| git_command(command, arguments)),
    }
}
