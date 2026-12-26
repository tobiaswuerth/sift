use crate::arguments::{Sorted, cluster_values, clustered, option_values, sorted};
use crate::grounds::Extent;
use crate::places::{ranged, spellings};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Manner {
    Removed,
    Made,
    Filled,
    Copied,
    Moved,
    Renamed,
    Linked,
    Owned,
    Unpacked,
    Packed,
    Archived,
    Patched,
}

struct Writer {
    names: &'static [&'static str],
    manner: Manner,
    aside: &'static [&'static str],
}

const COPY_FLAGS: &str = "abdfilnprsuvxHLPRTZ";
const LINK_KINDS: &[&str] = &["symboliclink", "junction", "hardlink"];
const VALUE: &str = "-value";
const CONTENTS: &str = "*";
const INTO_VARIABLE: &str = "-variable";
pub const HERE_FOLDER: &str = ".";
const SYNCING: &str = "rsync";
const SWEEPING: &[&str] = &["robocopy", "xcopy"];
const INSTALLING: &str = "install";
const FOLDERS_ONLY: &str = "--directory";
const LIKE_ANOTHER: &str = "--reference";
const PERMISSION_LETTERS: &str = "rwxXstugo";
const VALUED_CONTENT: &[&str] = &["set-content", "sc", "add-content", "ac", "set-item", "si"];
const PACKERS: &[&str] = &["gzip", "gunzip"];
const TO_OUTPUT: &[&str] = &["--stdout", "--to-stdout"];
const PACKER_FLAGS: &str = "dfklnNqrtv123456789";
const PATCH_FOLDER: &[&str] = &["--directory"];

const WRITERS: &[Writer] = &[
    Writer {
        names: &["rm", "ri", "remove-item", "rmdir", "rd", "del", "erase", "unlink", "shred", "gzip", "gunzip"],
        manner: Manner::Removed,
        aside: &[],
    },
    Writer { names: &["mkdir", "md"], manner: Manner::Made, aside: &["-m", "--mode"] },
    Writer { names: &["ni", "new-item", "tee", "sponge", "clear-item", "cli"], manner: Manner::Made, aside: &[] },
    Writer { names: &["touch"], manner: Manner::Made, aside: &["-d", "--date", "-r", "--reference", "-t"] },
    Writer { names: &["truncate"], manner: Manner::Made, aside: &["-s", "--size", "-r", "--reference"] },
    Writer { names: &["rustfmt"], manner: Manner::Made, aside: &["--edition", "--config", "--config-path", "--emit"] },
    Writer {
        names: &[
            "set-content",
            "sc",
            "add-content",
            "ac",
            "out-file",
            "clear-content",
            "clc",
            "tee-object",
            "set-item",
            "si",
            "export-csv",
            "epcsv",
            "export-clixml",
        ],
        manner: Manner::Filled,
        aside: &["-delimiter", "-width", "-variable", "-depth"],
    },
    Writer { names: &["zip"], manner: Manner::Archived, aside: &[] },
    Writer { names: &["patch"], manner: Manner::Patched, aside: &["-i", "--input", "-p", "--strip"] },
    Writer {
        names: &["cp", "copy", "cpi", "copy-item", "rsync", "scp", "install", "xcopy", "robocopy"],
        manner: Manner::Copied,
        aside: &["-m", "-o", "-g", "-S", "--suffix", "-e", "--exclude", "--include", "--mode", "--owner", "--group"],
    },
    Writer { names: &["mv", "move", "mi", "move-item"], manner: Manner::Moved, aside: &["-S", "--suffix"] },
    Writer { names: &["ren", "rni", "rename-item"], manner: Manner::Renamed, aside: &[] },
    Writer { names: &["ln", "mklink"], manner: Manner::Linked, aside: &["-S", "--suffix"] },
    Writer { names: &["chmod", "chown", "chgrp"], manner: Manner::Owned, aside: &["--reference"] },
    Writer { names: &["expand-archive"], manner: Manner::Unpacked, aside: &[] },
    Writer { names: &["compress-archive"], manner: Manner::Packed, aside: &["-compressionlevel"] },
];

#[derive(Clone)]
pub struct Target {
    pub word: String,
    pub landing: Option<String>,
    pub extent: Extent,
}

impl Target {
    #[must_use]
    pub fn alone(word: &str) -> Self {
        Self { word: word.to_owned(), landing: None, extent: Extent::Alone }
    }

    #[must_use]
    pub fn whole(word: &str) -> Self {
        Self { word: word.to_owned(), landing: None, extent: Extent::Whole }
    }

    #[must_use]
    pub fn landing(source: &str, into: &str) -> Self {
        Self { word: into.to_owned(), landing: Some(last_part(source).to_owned()), extent: Extent::Whole }
    }

    #[must_use]
    pub fn place(&self) -> String {
        self.landing.as_ref().map_or_else(|| self.word.clone(), |name| format!("{}/{name}", self.word))
    }
}

#[must_use]
pub fn writes(name: &str) -> bool {
    WRITERS.iter().any(|writer| writer.names.contains(&name))
}

fn last_part(path: &str) -> &str {
    let written = path.trim_end_matches(['/', '\\']);
    match written.rsplit(['/', '\\']).next().unwrap_or(written) {
        "" | "." | ".." => CONTENTS,
        name => name,
    }
}

fn beside(path: &str, name: &str) -> String {
    let folder = path.strip_suffix(last_part(path)).unwrap_or_default();
    format!("{folder}{name}")
}

fn carried(found: Sorted) -> Vec<Target> {
    let Sorted { mut plain, into, .. } = found;
    let last = if into.is_none() && plain.len() > 1 { plain.pop() } else { None };
    let into = into.or(last).unwrap_or_else(|| HERE_FOLDER.to_owned());
    let unread = plain.iter().filter(|source| ranged(source)).map(|source| Target::alone(source));
    let landed = plain.iter().flat_map(|source| spellings(source)).map(|source| Target::landing(&source, &into));
    unread.chain(landed).collect()
}

fn relocated(found: Sorted) -> Vec<Target> {
    let sources = if found.into.is_some() { found.plain.len() } else { found.plain.len().saturating_sub(1).max(1) };
    let gone: Vec<Target> = found.plain.iter().take(sources).map(|source| Target::whole(source)).collect();
    [gone, carried(found)].concat()
}

fn renamed(found: Sorted) -> Vec<Target> {
    let Sorted { plain, into, .. } = found;
    let mut words = plain.into_iter();
    let Some(old) = words.next() else { return Vec::new() };
    let new = into.or_else(|| words.next()).map(|new| Target::alone(&beside(&old, &new)));
    std::iter::once(Target::whole(&old)).chain(new).collect()
}

fn made(found: &Sorted, arguments: &[String]) -> Vec<Target> {
    let links = arguments.iter().any(|word| LINK_KINDS.contains(&word.to_lowercase().as_str()));
    let ends = option_values(arguments, &[VALUE]).into_iter().filter(|_| links);
    let folder = found.plain.first().map_or(HERE_FOLDER, String::as_str);
    let named = found.name.iter().map(|name| Target::landing(name, folder));
    let place = if links { Target::whole } else { Target::alone };
    found.plain.iter().cloned().chain(ends).map(|word| place(&word)).chain(named).collect()
}

fn swept(name: &str, arguments: &[String]) -> bool {
    SWEEPING.contains(&name) || (name == SYNCING && arguments.iter().any(|word| word.starts_with("--delete")))
}

#[must_use]
pub fn fed_by_pipe(name: &str) -> bool {
    let taking = [Manner::Removed, Manner::Moved, Manner::Renamed, Manner::Filled];
    WRITERS.iter().any(|writer| writer.names.contains(&name) && taking.contains(&writer.manner))
}

fn copied(name: &str, arguments: &[String], mut found: Sorted) -> Vec<Target> {
    let folders = |word: &String| word == FOLDERS_ONLY || clustered(word, 'd', COPY_FLAGS).is_some();
    if name == INSTALLING && arguments.iter().any(folders) {
        return found.into.iter().chain(&found.plain).map(|word| Target::alone(word)).collect();
    }
    if swept(name, arguments) {
        return found.into.iter().chain(found.plain.get(1)).map(|word| Target::whole(word)).collect();
    }
    if name == SYNCING {
        found.plain.iter_mut().filter(|source| source.ends_with('/')).for_each(|source| source.push_str(CONTENTS));
    }
    carried(found)
}

fn second(found: Sorted) -> Option<String> {
    found.into.or_else(|| found.plain.into_iter().nth(1))
}

fn minus_mode(word: &str) -> bool {
    word.strip_prefix('-')
        .is_some_and(|mode| !mode.is_empty() && mode.chars().all(|letter| PERMISSION_LETTERS.contains(letter)))
}

fn patched(arguments: &[String], found: &Sorted) -> Vec<Target> {
    let folder = [option_values(arguments, PATCH_FOLDER), cluster_values(arguments, 'd', "")].concat().pop();
    match folder {
        Some(folder) => vec![Target::whole(&folder)],
        None if found.plain.is_empty() => vec![Target::whole(HERE_FOLDER)],
        None => found.plain.iter().map(|word| Target::alone(word)).collect(),
    }
}

fn kept(name: &str, manner: Manner, arguments: &[String], found: &Sorted) -> Vec<Target> {
    let alone = |most: usize| found.plain.iter().take(most).map(|word| Target::alone(word)).collect();
    if manner == Manner::Archived {
        return alone(1);
    }
    if manner == Manner::Patched {
        return patched(arguments, found);
    }
    if manner == Manner::Owned {
        let like = arguments.iter().any(|word| word.starts_with(LIKE_ANOTHER) || minus_mode(word));
        return found.plain.iter().skip(usize::from(!like)).map(|word| Target::whole(word)).collect();
    }
    alone(if VALUED_CONTENT.contains(&name) { found.first } else { usize::MAX })
}

fn removed(name: &str, arguments: &[String], found: &Sorted) -> Vec<Target> {
    let shown = |word: &String| TO_OUTPUT.contains(&word.as_str()) || clustered(word, 'c', PACKER_FLAGS).is_some();
    if PACKERS.contains(&name) && arguments.iter().any(shown) {
        return Vec::new();
    }
    found.plain.iter().map(|word| Target::whole(word)).collect()
}

fn written(writer: &Writer, name: &str, arguments: &[String], found: Sorted) -> Vec<Target> {
    match writer.manner {
        Manner::Removed => removed(name, arguments, &found),
        Manner::Made => made(&found, arguments),
        Manner::Filled | Manner::Archived | Manner::Patched | Manner::Owned => {
            kept(name, writer.manner, arguments, &found)
        }
        Manner::Copied => copied(name, arguments, found),
        Manner::Moved => relocated(found),
        Manner::Renamed => renamed(found),
        Manner::Linked => found.into.iter().chain(&found.plain).map(|word| Target::whole(word)).collect(),
        Manner::Unpacked => vec![Target::whole(&second(found).unwrap_or_else(|| HERE_FOLDER.to_owned()))],
        Manner::Packed => second(found).iter().map(|word| Target::alone(word)).collect(),
    }
}

#[must_use]
pub fn targets(name: &str, arguments: &[String], fed: &[String]) -> Vec<Target> {
    let Some(writer) = WRITERS.iter().find(|writer| writer.names.contains(&name)) else { return Vec::new() };
    let mut found = sorted(name, arguments, writer.aside);
    if matches!(writer.manner, Manner::Copied | Manner::Moved | Manner::Linked) {
        found.into = cluster_values(arguments, 't', COPY_FLAGS).pop().or(found.into);
    }
    if found.plain.is_empty() && writer.manner == Manner::Filled {
        let kept = arguments.iter().any(|word| word.eq_ignore_ascii_case(INTO_VARIABLE));
        return if kept { Vec::new() } else { fed.iter().map(|word| Target::whole(word)).collect() };
    }
    if found.plain.is_empty() {
        found.plain = fed.to_vec();
        found.first = fed.len();
    }
    written(writer, name, arguments, found)
}
