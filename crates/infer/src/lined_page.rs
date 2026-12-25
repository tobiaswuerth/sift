use crate::line_reader::LinesReader;
use crate::lines::page_text::{RegionSaid, every_region, page_text, standing};
use crate::lines::region_texts::RegionText;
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

pub(crate) fn lined_text(lined: &[LinedRegion], labels: &[String]) -> String {
    let said = lined.iter().map(|LinedRegion { region, text }| RegionSaid {
        label: region.label(labels),
        corners: region.corners,
        text,
    });
    page_text(&said.collect::<Vec<RegionSaid<'_>>>()).text
}
