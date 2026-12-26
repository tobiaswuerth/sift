use crate::sources::Source;

pub const MOST_LINES: usize = 400;
pub const WIDEST: usize = 120;

fn counted(source: &Source) -> usize {
    source.lines.iter().map(|line| line.chars().count().div_ceil(WIDEST).max(1)).sum()
}

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let long = sources.iter().map(|source| (source, counted(source))).filter(|(_, lines)| *lines > MOST_LINES);
    long.map(|(source, lines)| {
        let wide = if lines > source.lines.len() { ", a line counting once for each 120 letters" } else { "" };
        format!("{} has {lines} lines{wide}, the most is {MOST_LINES}: split the module", source.path)
    })
    .collect()
}
