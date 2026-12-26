use crate::arguments::{cluster_values, clustered, option_values, sorted};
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

fn names_script(word: &str, scripting: &[&str]) -> bool {
    scripting.iter().any(|option| {
        let joined = word.strip_prefix(option).is_some_and(|value| value.starts_with('='));
        let short = option.strip_prefix('-').and_then(|letter| letter.chars().next()).filter(|_| option.len() == 2);
        word == *option || joined || short.is_some_and(|letter| clustered(word, letter, EDITOR_FLAGS).is_some())
    })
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
    let found = sorted(name, arguments, &[scripting, libraries].concat()).plain;
    let scripted = arguments.iter().any(|word| names_script(word, scripting));
    let files: Vec<String> = found.into_iter().skip(usize::from(!scripted)).collect();
    let files = if files.is_empty() { fed.to_vec() } else { files };
    files.iter().filter(|_| edits).map(|word| Target::whole(word)).collect()
}

fn sed_written(arguments: &[String]) -> Vec<Target> {
    let mut found = Vec::new();
    for script in arguments {
        for (at, mark) in script.match_indices("w ") {
            let (before, after) = script.split_at(at);
            let ends = before.ends_with("/g") || !before.ends_with(char::is_alphanumeric);
            let named = after.strip_prefix(mark).and_then(|after| after.split(['\n', ';', '}']).next());
            found.extend(named.filter(|_| ends).map(|word| Target::alone(word.trim())));
        }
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
    let lists = arguments.iter().any(|word| word.starts_with('-') && word.contains(UNZIP_LISTING));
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
    let roots: Vec<String> = arguments.iter().take_while(options).cloned().collect();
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
        "sed" => [edited(name, arguments, fed), sed_written(arguments)].into_iter().flatten().collect(),
        _ if EDITORS.contains(&name) => edited(name, arguments, fed),
        _ => Vec::new(),
    };
    stated(name, arguments).iter().map(|word| Target::alone(word)).chain(more).collect()
}
