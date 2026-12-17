use crate::sources::Source;

pub const MOST: usize = 400;

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let long = sources.iter().filter(|source| source.lines.len() > MOST);
    long.map(|source| format!("{} has {} lines, the most is {MOST}: split the module", source.path, source.lines.len()))
        .collect()
}
