use crate::arguments::{cluster_values, clustered, option_values};
use crate::bodies::Cut;
use crate::places::UNREAD_MARK;
use crate::writers::{HERE_FOLDER, Target};

struct Outlet {
    names: &'static [&'static str],
    short: Option<char>,
    flags: &'static str,
    long: &'static [&'static str],
}

const CURL_FLAGS: &str = "#0123456BfgGhiIjJkLlMnNOpqRsSvZ";
const OUTLETS: &[Outlet] = &[
    Outlet { names: &["curl"], short: Some('o'), flags: CURL_FLAGS, long: &["--output", "-outfile"] },
    Outlet { names: &["wget"], short: Some('O'), flags: "bcFqvN", long: &["--output-document", "-outfile"] },
    Outlet {
        names: &["iwr", "invoke-webrequest", "irm", "invoke-restmethod"],
        short: None,
        flags: "",
        long: &["-outfile"],
    },
    Outlet { names: &["sort"], short: Some('o'), flags: "bcCdfghiMmnrRsuVz", long: &["--output"] },
    Outlet {
        names: &["start-process", "saps"],
        short: None,
        flags: "",
        long: &["-redirectstandardoutput", "-redirectstandarderror"],
    },
    Outlet { names: &[FINDING], short: None, flags: "", long: &["-fprint", "-fprintf", "-fprint0", "-fls"] },
];
pub const FINDING: &str = "find";
const EDITORS: &[&str] = &["sed", "perl", "ruby", "awk", "gawk"];
const ARCHIVERS: &[&str] = &["tar", "unzip", "dd"];
const EDITOR_FLAGS: &str = "0aElnprsuWwz";
const SED_SCRIPTED: &[&str] = &["-e", "-f", "--expression", "--file"];
const AWK_SCRIPTED: &[&str] = &["-f", "--file"];
const AWK_LIBRARIES: &[&str] = &["-i", "--include"];
const PERL_SCRIPTED: &[&str] = &["-e", "-E"];
const IN_PLACE: &str = "--in-place";
const AWK_IN_PLACE: &str = "inplace";
const TAR_FLAGS: &str = "aBcdhijJklmnopPrStuUvwWxzZ";
const TAR_EXTRACTING: &[&str] = &["--extract", "--get"];
const TAR_PACKING: &[&str] = &["--create", "--append", "--update"];
const UNZIP_FLAGS: &str = "aCjKLMnoqX";
const UNZIP_LISTING: &[char] = &['l', 't', 'p', 'v', 'Z'];
const ADDRESS_MARK: &str = "://";
const REMOTE_NAME: &str = "--remote-name";
const FIND_LEADS: &[&str] = &["-L", "-H", "-P"];
const FIND_LEVEL: &str = "-O";
const MOST_COMMANDS: usize = 256;
const MOST_ADDRESSES: usize = 8;
const SED_BETWEEN: &[char] = &[' ', '\t', '\n', ';', '{', '}'];
const SED_ADDRESS: &[char] = &['$', ',', '!', '~', '+'];
const SED_FLAGS: &str = "gpIiMm";
const SED_LABELLED: &[char] = &['b', 't', 'T', ':'];
const SED_INSERTING: &[char] = &['a', 'i', 'c'];
const SED_TEXT: &[char] = &['r', 'R', '#'];
const SED_SINGLE: &str = "dDgGhHnNpPxz=FlLqQ";

fn stated(name: &str, arguments: &[String]) -> Vec<String> {
    let Some(outlet) = OUTLETS.iter().find(|outlet| outlet.names.contains(&name)) else { return Vec::new() };
    let short = outlet.short.map_or_default(|short| cluster_values(arguments, short, outlet.flags));
    [option_values(arguments, outlet.long), short].concat()
}

fn fetched(name: &str, arguments: &[String]) -> Vec<Target> {
    let remote = |word: &String| word.starts_with(REMOTE_NAME) || clustered(word, 'O', CURL_FLAGS).is_some();
    let keeps = if name == "curl" { arguments.iter().any(remote) } else { stated(name, arguments).is_empty() };
    let folders =
        [option_values(arguments, &["--output-dir", "--directory-prefix"]), cluster_values(arguments, 'P', "q")];
    let folder = folders.concat().pop().unwrap_or_else(|| HERE_FOLDER.to_owned());
    let addresses = arguments.iter().filter(|word| keeps && word.contains(ADDRESS_MARK));
    addresses.map(|address| Target::landing(address.split(['?', '#']).next().unwrap_or_default(), &folder)).collect()
}

struct Edited {
    files: Vec<String>,
    scripts: Vec<String>,
}

enum ScriptGiven<'word> {
    Next,
    Joined(&'word str),
}

fn script_given<'word>(word: &'word str, scripting: &[&str]) -> Option<ScriptGiven<'word>> {
    scripting.iter().find_map(|option| {
        if word == *option {
            return Some(ScriptGiven::Next);
        }
        if let Some(value) = word.strip_prefix(option).and_then(|value| value.strip_prefix('=')) {
            return Some(ScriptGiven::Joined(value));
        }
        let letter = option.strip_prefix('-').and_then(|letter| letter.chars().next()).filter(|_| option.len() == 2)?;
        let joined = clustered(word, letter, EDITOR_FLAGS)?;
        Some(if joined.is_empty() { ScriptGiven::Next } else { ScriptGiven::Joined(joined) })
    })
}

fn sorted_out(arguments: &[String], scripting: &[&str], libraries: &[&str]) -> Edited {
    let (mut plain, mut scripts) = (Vec::new(), Vec::new());
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        match script_given(word, scripting) {
            Some(ScriptGiven::Next) => scripts.extend(words.next().cloned()),
            Some(ScriptGiven::Joined(script)) => scripts.push(script.to_owned()),
            None if libraries.contains(&word.as_str()) => drop(words.next()),
            None if word.starts_with('-') && word != "-" => {}
            None => plain.push(word.clone()),
        }
    }
    let leading = usize::from(scripts.is_empty());
    scripts.extend(plain.iter().take(leading).cloned());
    Edited { files: plain.into_iter().skip(leading).collect(), scripts }
}

fn edited(name: &str, arguments: &[String], fed: &[String]) -> Vec<Target> {
    let scripting = match name {
        "sed" => SED_SCRIPTED,
        "awk" | "gawk" => AWK_SCRIPTED,
        _ => PERL_SCRIPTED,
    };
    let edits = if scripting == AWK_SCRIPTED {
        option_values(arguments, AWK_LIBRARIES).iter().any(|library| library == AWK_IN_PLACE)
    } else {
        arguments.iter().any(|word| word.starts_with(IN_PLACE) || clustered(word, 'i', EDITOR_FLAGS).is_some())
    };
    let libraries: &[&str] = if scripting == AWK_SCRIPTED { AWK_LIBRARIES } else { &[] };
    let Edited { files, scripts } = sorted_out(arguments, scripting, libraries);
    let files = if files.is_empty() { fed.to_vec() } else { files };
    let named =
        if name == "sed" { scripts.iter().flat_map(|script| sed_written(script)).collect() } else { Vec::new() };
    files.iter().filter(|_| edits).map(|word| Target::whole(word)).chain(named).collect()
}

fn delimited(text: &str, mark: char) -> Option<&str> {
    let mut escaped = false;
    for (at, letter) in text.char_indices() {
        if letter == mark && !escaped {
            return text.get(at.saturating_add(mark.len_utf8())..);
        }
        escaped = letter == '\\' && !escaped;
    }
    None
}

fn addressed(script: &str) -> &str {
    let mut rest = script;
    for _ in 0..MOST_ADDRESSES {
        rest = rest.trim_start_matches(SED_BETWEEN);
        let regex = rest.strip_prefix('/').and_then(|inner| delimited(inner, '/'));
        let plain = rest.strip_prefix(|letter: char| letter.is_ascii_digit() || SED_ADDRESS.contains(&letter));
        let Some(after) = regex.or(plain) else { break };
        rest = after;
    }
    rest
}

fn line(text: &str) -> Cut<'_> {
    let (taken, rest) = text.split_once('\n').unwrap_or((text, ""));
    Cut { taken, rest }
}

fn flagged<'script>(flags: &'script str, found: &mut Vec<Target>) -> &'script str {
    let plain = |letter: char| letter.is_ascii_digit() || SED_FLAGS.contains(letter);
    let after = flags.trim_start_matches(plain);
    match after.chars().next() {
        Some('w') => {
            let named = line(after.get(1..).unwrap_or_default());
            found.push(Target::alone(named.taken.trim()));
            named.rest
        }
        Some('e') => {
            found.push(Target::alone(UNREAD_MARK));
            ""
        }
        _ => after,
    }
}

fn substituted<'script>(after: &'script str, found: &mut Vec<Target>) -> Option<&'script str> {
    let mark = after.chars().next()?;
    let flags = delimited(after.get(mark.len_utf8()..)?, mark).and_then(|replacement| delimited(replacement, mark))?;
    Some(flagged(flags, found))
}

fn transliterated(after: &str) -> Option<&str> {
    let mark = after.chars().next()?;
    delimited(after.get(mark.len_utf8()..)?, mark).and_then(|into| delimited(into, mark))
}

fn commanded<'script>(command: char, after: &'script str, found: &mut Vec<Target>) -> &'script str {
    match command {
        's' => substituted(after, found).unwrap_or_default(),
        'y' => transliterated(after).unwrap_or_default(),
        'w' | 'W' => {
            found.push(Target::alone(line(after).taken.trim()));
            line(after).rest
        }
        'e' => {
            found.push(Target::alone(UNREAD_MARK));
            ""
        }
        _ => passed(command, after),
    }
}

fn inserted(after: &str) -> &str {
    let mut rest = after;
    for _ in 0..MOST_COMMANDS {
        let Cut { taken, rest: later } = line(rest);
        rest = later;
        if !taken.ends_with('\\') {
            break;
        }
    }
    rest
}

fn passed(command: char, after: &str) -> &str {
    if SED_LABELLED.contains(&command) {
        return after.split_once([';', '\n']).map_or("", |(_, later)| later);
    }
    if SED_INSERTING.contains(&command) {
        return inserted(after);
    }
    if SED_TEXT.contains(&command) {
        return line(after).rest;
    }
    if SED_SINGLE.contains(command) { after } else { "" }
}

fn sed_written(script: &str) -> Vec<Target> {
    let mut found = Vec::new();
    let mut rest = script;
    for _ in 0..MOST_COMMANDS {
        rest = addressed(rest);
        let Some(command) = rest.chars().next() else { break };
        rest = commanded(command, rest.get(command.len_utf8()..).unwrap_or_default(), &mut found);
    }
    found
}

fn unpacked(arguments: &[String]) -> Vec<Target> {
    let mut words = arguments.to_vec();
    if let Some(first) = words.first_mut().filter(|first| !first.starts_with('-')) {
        first.insert(0, '-');
    }
    let does = |flags: &[char], long: &[&str]| {
        words.iter().any(|word| {
            let cluster = word.strip_prefix('-').is_some_and(|cluster| cluster.starts_with(char::is_alphabetic));
            (cluster && word.contains(flags)) || long.contains(&word.as_str())
        })
    };
    if does(&['x'], TAR_EXTRACTING) {
        let into = [option_values(&words, &["--directory"]), cluster_values(&words, 'C', TAR_FLAGS)].concat().pop();
        return vec![Target::whole(&into.unwrap_or_else(|| HERE_FOLDER.to_owned()))];
    }
    let archive = [option_values(&words, &["--file"]), cluster_values(&words, 'f', TAR_FLAGS)].concat();
    archive.iter().filter(|_| does(&['c', 'r', 'u'], TAR_PACKING)).map(|word| Target::alone(word)).collect()
}

fn unzipped(arguments: &[String]) -> Vec<Target> {
    let options = arguments.iter().filter(|word| clustered(word, 'd', UNZIP_FLAGS).is_none());
    let lists = options.into_iter().any(|word| word.starts_with('-') && word.contains(UNZIP_LISTING));
    let into = cluster_values(arguments, 'd', UNZIP_FLAGS).pop().unwrap_or_else(|| HERE_FOLDER.to_owned());
    if lists { Vec::new() } else { vec![Target::whole(&into)] }
}

#[must_use]
pub fn gives_out(name: &str) -> bool {
    OUTLETS.iter().any(|outlet| outlet.names.contains(&name)) || EDITORS.contains(&name) || ARCHIVERS.contains(&name)
}

#[must_use]
pub fn searched(arguments: &[String]) -> Vec<String> {
    let options = |word: &&String| !word.starts_with(['-', '(', '!']);
    let leading = |word: &&String| FIND_LEADS.contains(&word.as_str()) || word.starts_with(FIND_LEVEL);
    let roots: Vec<String> = arguments.iter().skip_while(leading).take_while(options).cloned().collect();
    if roots.is_empty() { vec![HERE_FOLDER.to_owned()] } else { roots }
}

#[must_use]
pub fn outlets(name: &str, arguments: &[String], fed: &[String]) -> Vec<Target> {
    let more = match name {
        "curl" | "wget" => fetched(name, arguments),
        "tar" => unpacked(arguments),
        "unzip" => unzipped(arguments),
        "dd" => arguments.iter().filter_map(|word| word.strip_prefix("of=")).map(Target::alone).collect(),
        FINDING if arguments.iter().any(|word| word == "-delete") => {
            searched(arguments).iter().map(|root| Target::whole(root)).collect()
        }
        _ if EDITORS.contains(&name) => edited(name, arguments, fed),
        _ => Vec::new(),
    };
    stated(name, arguments).iter().map(|word| Target::alone(word)).chain(more).collect()
}
