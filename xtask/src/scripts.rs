use crate::arguments::sorted;
use crate::grounds::Extent;
use crate::reserved::{HELD_PROGRAMS, named, reserved};
use crate::writers::Target;

const INTERPRETERS: &[&str] =
    &["python", "python3", "py", "node", "deno", "bun", "ruby", "perl", "php", "lua", "awk", "gawk"];
const AWKS: &[&str] = &["awk", "gawk"];
const AWK_ASIDE: &[&str] = &["-F", "-v", "-f", "--file", "-i", "--include"];
const SCRIPT_ENDINGS: &[char] = &['c', 'e', 'E', 'p'];
const SCRIPT_LEADS: &[&str] = &["-c", "-e", "-E"];
const SCRIPT_WORDS: &[&str] = &["--eval", "--print", "eval"];
const LONGEST_CLUSTER: usize = 4;
const FROM_INPUT: &str = "-";
const QUOTE_MARKS: &[char] = &['"', '\'', '`'];
const WORD_ENDS: &[char] =
    &['"', '\'', '`', ' ', '\t', '\n', '\r', ';', ',', '(', ')', '[', ']', '{', '}', '=', '+', '>', '<'];
const PATTERN_MARKS: &[char] = &['*', '?'];
const OUTPUT_CALL: &str = "stdout.write";
const WRITING_SIGNS: &[&str] = &[
    "write",
    "unlink",
    "remove",
    "rmtree",
    "rmdir",
    "rename",
    "truncate",
    "mkdir",
    "makedirs",
    "touch",
    "copy",
    "move(",
    "delete",
    "appendfile",
    "rmsync",
    "symlink",
    "chmod",
    "replace(",
];
const OPENING_CALL: &str = "open";
const WRITING_MODES: &[char] = &['w', 'a', 'x', '+'];
const MODE_LETTERS: &str = "rwaxbt+";
const MODE_LEADS: &[&str] = &[",", "mode=", "("];
const RUNNING_SIGNS: &[&str] = &["system", "popen", "subprocess", "spawn", "exec", "run(", "`", "qx"];
const TYPE_CALL: &str = "]::";
const FILE_TYPES: &[&str] = &["file", "directory", "writer"];
const WRITER_TYPE: &str = "writer";
const NEW: &str = "new";
const WRITE: &str = "write";
struct TypeWriter {
    method: &'static str,
    first: usize,
    count: usize,
    extent: Extent,
}

const TYPE_WRITERS: &[TypeWriter] = &[
    TypeWriter { method: "move", first: 0, count: 2, extent: Extent::Whole },
    TypeWriter { method: "replace", first: 0, count: 2, extent: Extent::Whole },
    TypeWriter { method: "copy", first: 1, count: 1, extent: Extent::Alone },
    TypeWriter { method: "delete", first: 0, count: 1, extent: Extent::Whole },
    TypeWriter { method: WRITE, first: 0, count: 1, extent: Extent::Alone },
    TypeWriter { method: "append", first: 0, count: 1, extent: Extent::Alone },
    TypeWriter { method: "create", first: 0, count: 1, extent: Extent::Alone },
    TypeWriter { method: "setattributes", first: 0, count: 1, extent: Extent::Alone },
];
const OPEN_MODES: &[&str] = &["create", "createnew", "openorcreate", "append", "truncate", "write", "readwrite"];

#[must_use]
pub fn interprets(name: &str) -> bool {
    INTERPRETERS.contains(&name) || name.starts_with("python3.")
}

#[must_use]
pub fn scripts(name: &str, arguments: &[String], handed: &[String]) -> Vec<String> {
    let found = sorted(name, arguments, if AWKS.contains(&name) { AWK_ASIDE } else { &[] });
    if AWKS.contains(&name) {
        return found.plain.into_iter().take(1).collect();
    }
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let cluster = word.starts_with('-') && word.len() <= LONGEST_CLUSTER && word.ends_with(SCRIPT_ENDINGS);
        if cluster || SCRIPT_WORDS.contains(&word.as_str()) {
            return words.next().cloned().into_iter().collect();
        }
        if SCRIPT_LEADS.iter().any(|lead| word.starts_with(lead)) {
            return vec![word.clone()];
        }
    }
    if found.plain.first().is_none_or(|first| first == FROM_INPUT) { handed.to_vec() } else { Vec::new() }
}

fn opens_to_write(script: &str) -> bool {
    let pieces: Vec<&str> = script.split(QUOTE_MARKS).collect();
    let mode = |piece: &str| piece.contains(WRITING_MODES) && piece.chars().all(|letter| MODE_LETTERS.contains(letter));
    script.contains(OPENING_CALL)
        && pieces.windows(2).any(|pair| {
            matches!(pair, [before, piece] if mode(piece) && MODE_LEADS.iter().any(|lead| before.trim_end().ends_with(lead)))
        })
}

fn said(script: &str) -> Vec<String> {
    script.split(WORD_ENDS).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

fn quoted(script: &str) -> Vec<String> {
    let inside = script.split(QUOTE_MARKS).skip(1).step_by(2);
    inside.flat_map(said).filter(|word| !word.contains(PATTERN_MARKS)).collect()
}

fn started(line: &str) -> Vec<&str> {
    RUNNING_SIGNS.iter().filter_map(|sign| line.split_once(sign)).map(|(_, rest)| rest).collect()
}

fn run(script: &str) -> Vec<&str> {
    script.lines().flat_map(started).collect()
}

#[must_use]
pub fn script_places(name: &str, script: &str) -> Vec<String> {
    let lowered = script.to_lowercase().replace(OUTPUT_CALL, "");
    let writes = (AWKS.contains(&name) && lowered.contains('>'))
        || WRITING_SIGNS.iter().any(|sign| lowered.contains(sign))
        || opens_to_write(&lowered);
    if writes { quoted(script) } else { Vec::new() }
}

#[must_use]
pub fn script_reserved(script: &str) -> Option<String> {
    run(script).into_iter().find_map(|started| {
        let words = said(started);
        words.iter().enumerate().find_map(|(at, word)| {
            let name = named(word);
            let rest = words.get(at.saturating_add(1)..).unwrap_or_default();
            HELD_PROGRAMS.contains(&name.as_str()).then(|| reserved(&name, rest)).flatten()
        })
    })
}

fn writes_type(kind: &str, method: &str, arguments: &[String]) -> bool {
    let modes = || arguments.iter().any(|word| OPEN_MODES.contains(&word.to_lowercase().as_str()));
    (method == NEW && kind.contains(WRITER_TYPE)) || (method == OPENING_CALL && modes())
}

#[must_use]
pub fn type_call(words: &[String]) -> Vec<Target> {
    let Some(at) = words.iter().position(|word| word.contains(TYPE_CALL)) else { return Vec::new() };
    let called = words.get(at).map_or_default(|word| word.to_lowercase());
    let (kind, method) = called.rsplit_once(TYPE_CALL).unwrap_or_default();
    let arguments = words.get(at.saturating_add(1)..).unwrap_or_default();
    let method = if writes_type(kind, method, arguments) { WRITE } else { method };
    let files = FILE_TYPES.iter().any(|known| kind.contains(known));
    let writer = TYPE_WRITERS.iter().find(|writer| files && method.contains(writer.method));
    let Some(TypeWriter { first, count, extent, .. }) = writer else { return Vec::new() };
    let taken = arguments.iter().skip(*first).take(*count);
    taken.map(|word| Target { word: word.clone(), landing: None, extent: *extent }).collect()
}
