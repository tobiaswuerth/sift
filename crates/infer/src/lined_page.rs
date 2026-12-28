use crate::line_reader::LinesReader;
use crate::lines::region_texts::RegionText;
use crate::lines::standing::{every_region, standing};
use crate::page_regions::{CORNER_NUMBERS, PageRegion};
use crate::patches::Raster;
use crate::session::Breakdown;

const NOWHERE: PageRegion =
    PageRegion { kind: usize::MAX, sure: 0.0, corners: [0.0; CORNER_NUMBERS], rank: usize::MAX };

pub(crate) struct LinedRegion {
    pub(crate) region: PageRegion,
    pub(crate) text: String,
}

pub(crate) fn lined_regions(
    lines: &mut LinesReader,
    page: &Raster<'_>,
    found: Vec<PageRegion>,
    labels: &[String],
) -> Result<Vec<LinedRegion>, Breakdown> {
    let regions = standing(found, labels);
    let texts = every_region(&regions, lines.texts(page, &regions)?);
    let placed = |RegionText { region, text }: RegionText| {
        let held = region.and_then(|place| regions.get(place)).cloned();
        LinedRegion { region: held.unwrap_or(NOWHERE), text }
    };
    Ok(texts.into_iter().map(placed).collect())
}
