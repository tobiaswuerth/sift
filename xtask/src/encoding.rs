use crate::sources::Source;

const MARK: char = '\u{feff}';

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let marked = sources.iter().filter(|source| source.lines.first().is_some_and(|line| line.starts_with(MARK)));
    marked
        .map(|source| format!("{} begins with a byte-order mark: save it as UTF-8 without one", source.path))
        .collect()
}
