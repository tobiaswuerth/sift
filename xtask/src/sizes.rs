use crate::sources::Source;

pub const MOST_LINES: usize = 400;

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let long = sources.iter().filter(|source| source.lines.len() > MOST_LINES);
    long.map(|source| {
        format!("{} has {} lines, the most is {MOST_LINES}: split the module", source.path, source.lines.len())
    })
    .collect()
}
