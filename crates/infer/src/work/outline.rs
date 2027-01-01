use sift_core::page::DecoderTask;
use sift_proto::calls::OutlinedRegion;

use crate::lined_page::LinedRegion;
use crate::page_regions::PageRegion;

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

pub(crate) fn unlined(regions: &[PageRegion], labels: &[String]) -> Vec<OutlinedRegion> {
    let told = |region: &PageRegion| {
        let label = region.label(labels);
        OutlinedRegion { label: label.to_owned(), corners: region.corners, text: String::new(), owed: task_of(label) }
    };
    regions.iter().map(told).collect()
}

pub(crate) fn lined(read: Vec<LinedRegion>, labels: &[String]) -> Vec<OutlinedRegion> {
    let told = |LinedRegion { region, text }: LinedRegion| {
        let label = region.label(labels);
        let owed = task_of(label).filter(|task| *task != DecoderTask::Text);
        OutlinedRegion { label: label.to_owned(), corners: region.corners, text, owed }
    };
    read.into_iter().map(told).collect()
}
