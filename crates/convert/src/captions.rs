use sift_core::num::thin;
use sift_core::page::PageArea;

use crate::outline::Tract;
use crate::painting::Patch;
use crate::paragraphs::PrintedLine;

pub(crate) fn lines_above(area: PageArea, page: &Patch, text: &str, lines: &[Option<PrintedLine>]) -> usize {
    let figure = page.part(area);
    let beside = |line: &PrintedLine| line.place.left <= figure.right && line.right >= figure.left;
    let near = || lines.iter().enumerate().filter_map(|(at, line)| Some((at, line.filter(beside)?.place.baseline)));
    let below =
        near().filter(|(_, baseline)| *baseline <= figure.bottom).max_by(|(_, one), (_, other)| one.total_cmp(other));
    let above =
        near().filter(|(_, baseline)| *baseline >= figure.top).min_by(|(_, one), (_, other)| one.total_cmp(other));
    let after = above.map(|(at, _)| at.saturating_add(1));
    let before = below.map(|(at, _)| at).or(after).unwrap_or(usize::MAX);
    text.lines().take(before).filter(|line| !line.trim().is_empty()).count()
}

pub(crate) fn tracts_above(tracts: &[Tract], lines: usize) -> u32 {
    let mut taken = 0_usize;
    let begun_above = |tract: &&Tract| {
        let above = taken < lines;
        taken = taken.saturating_add(tract.lines);
        above
    };
    thin(tracts.iter().filter(|tract| !tract.text.trim().is_empty()).take_while(begun_above).count())
}
