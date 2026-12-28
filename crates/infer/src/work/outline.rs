use sift_core::page::DecoderTask;
use sift_proto::calls::OutlinedRegion;
use sift_proto::page::Picture;

use crate::line_reader::LinesReader;
use crate::lined_page::{LinedRegion, lined_regions};
use crate::outlines::PageOutliner;
use crate::page_regions::PageRegion;
use crate::patches::Raster;
use crate::session::Breakdown;

const PICTURE_KINDS: [&str; 4] = ["image", "header_image", "footer_image", "seal"];
const FORMULA_KINDS: [&str; 2] = ["display_formula", "inline_formula"];
const PAGE_NUMBER: &str = "number";

fn task_of(label: &str) -> Option<DecoderTask> {
    if PICTURE_KINDS.contains(&label) {
        return Some(DecoderTask::Picture);
    }
    let read = match label {
        PAGE_NUMBER => return None,
        "table" => DecoderTask::Table,
        "chart" => DecoderTask::Chart,
        formula if FORMULA_KINDS.contains(&formula) => DecoderTask::Formula,
        _ => DecoderTask::Text,
    };
    Some(read)
}

fn raster(picture: &Picture) -> Raster<'_> {
    let far = |side: u32| usize::try_from(side).unwrap_or(usize::MAX);
    Raster { height: far(picture.height()), width: far(picture.width()), pixels: picture.pixels() }
}

fn unlined(regions: &[PageRegion], labels: &[String]) -> Vec<OutlinedRegion> {
    let told = |region: &PageRegion| {
        let label = region.label(labels);
        OutlinedRegion { label: label.to_owned(), corners: region.corners, text: String::new(), owed: task_of(label) }
    };
    regions.iter().map(told).collect()
}

fn lined(read: Vec<LinedRegion>, labels: &[String]) -> Vec<OutlinedRegion> {
    let told = |LinedRegion { region, text }: LinedRegion| {
        let label = region.label(labels);
        let owed = task_of(label).filter(|task| *task != DecoderTask::Text);
        OutlinedRegion { label: label.to_owned(), corners: region.corners, text, owed }
    };
    read.into_iter().map(told).collect()
}

pub struct PageOutlines<'a> {
    pub outliner: &'a mut PageOutliner,
    pub lines: Option<&'a mut LinesReader>,
    pub labels: &'a [String],
}

impl PageOutlines<'_> {
    pub fn outlined(&mut self, pages: &[Picture]) -> Result<Vec<Vec<OutlinedRegion>>, Breakdown> {
        let rasters: Vec<Raster<'_>> = pages.iter().map(raster).collect();
        let found = self.outliner.regions(&rasters)?;
        let mut told = Vec::with_capacity(pages.len());
        for (page, regions) in rasters.iter().zip(found) {
            told.push(match self.lines.as_deref_mut() {
                Some(lines) => lined(lined_regions(lines, page, regions, self.labels)?, self.labels),
                None => unlined(&regions, self.labels),
            });
        }
        Ok(told)
    }
}
