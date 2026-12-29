use sift_store::catalog::{Entry, Stamp};

pub(crate) const RECORD: Stamp = Stamp { size: u64::MAX, changed: u64::MAX };

pub(crate) fn escaped(id: &str) -> String {
    id.replace('%', "%25").replace(':', "%3A").replace('#', "%23")
}

pub(crate) fn unescaped(name: &str) -> String {
    name.replace("%23", "#").replace("%3A", ":").replace("%25", "%")
}

pub(crate) fn of_record(entry: &Entry) -> bool {
    entry.state.stamp() == Some(RECORD)
}

pub(crate) fn file_of(entry: &Entry) -> &str {
    let within = entry.path.rsplit_once('#').filter(|_| of_record(entry));
    within.map_or(entry.path.as_str(), |(file, _)| file)
}

pub(crate) fn below(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

pub(crate) fn inside_file(file: &str) -> String {
    format!("{file}#")
}

pub(crate) fn inside_of(file: &str, name: &str) -> String {
    format!("{}{}", inside_file(file), escaped(name))
}
