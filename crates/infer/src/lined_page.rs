use crate::lines::looks::LinesRead;
use crate::lines::region_texts::RegionText;
use crate::lines::standing::{every_region, standing};
use crate::page_regions::{CORNER_NUMBERS, PageRegion};

const NOWHERE: PageRegion =
    PageRegion { kind: usize::MAX, sure: 0.0, corners: [0.0; CORNER_NUMBERS], rank: usize::MAX };

pub(crate) struct LinedRegion {
    pub(crate) region: PageRegion,
    pub(crate) text: String,
}

pub(crate) fn lined_regions(read: &LinesRead, found: Vec<PageRegion>, labels: &[String]) -> Vec<LinedRegion> {
    let regions = standing(found, labels);
    let texts = every_region(&regions, read.placed(&regions));
    let placed = |RegionText { region, text }: RegionText| {
        let held = region.and_then(|place| regions.get(place)).cloned();
        LinedRegion { region: held.unwrap_or(NOWHERE), text }
    };
    texts.into_iter().map(placed).collect()
}
