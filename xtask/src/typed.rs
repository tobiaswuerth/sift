use crate::grounds::Extent;
use crate::reserved::named;
use crate::scripts::OPENING_CALL;
use crate::writers::Target;

const TYPE_CALL: &str = "]::";
const FILE_TYPES: &[&str] = &["file", "directory", "writer"];
const WRITER_TYPE: &str = "writer";
const STREAM_TYPE: &str = "filestream";
const MAKING: &str = "new-object";
const READING_METHOD: &str = "get";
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

fn writes_type(kind: &str, method: &str, arguments: &[String]) -> bool {
    let modes = || arguments.iter().any(|word| OPEN_MODES.contains(&word.to_lowercase().as_str()));
    (method == NEW && kind.contains(WRITER_TYPE)) || (method == OPENING_CALL && modes())
}

fn made_writer(words: &[String]) -> Option<Vec<Target>> {
    let at = words.iter().position(|word| named(word) == MAKING)?;
    let rest = words.get(at.saturating_add(1)..).unwrap_or_default();
    let kind = rest.first()?.to_lowercase();
    let writes = kind.contains(WRITER_TYPE) || kind.contains(STREAM_TYPE);
    writes.then(|| rest.get(1).map(|word| Target::alone(word)).into_iter().collect())
}

#[must_use]
pub fn type_call(words: &[String]) -> Vec<Target> {
    if let Some(made) = made_writer(words) {
        return made;
    }
    let Some(at) = words.iter().position(|word| word.contains(TYPE_CALL)) else { return Vec::new() };
    let called = words.get(at).map_or_default(|word| word.to_lowercase());
    let (kind, method) = called.rsplit_once(TYPE_CALL).unwrap_or_default();
    let arguments = words.get(at.saturating_add(1)..).unwrap_or_default();
    let method = if writes_type(kind, method, arguments) { WRITE } else { method };
    let files = FILE_TYPES.iter().any(|known| kind.contains(known)) && !method.starts_with(READING_METHOD);
    let writer = TYPE_WRITERS.iter().find(|writer| files && method.contains(writer.method));
    let Some(TypeWriter { first, count, extent, .. }) = writer else { return Vec::new() };
    let taken = arguments.iter().skip(*first).take(*count);
    taken.map(|word| Target { word: word.clone(), landing: None, extent: *extent }).collect()
}
