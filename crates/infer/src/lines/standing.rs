use sift_core::page_text::{held, nested};

use crate::lines::region_texts::RegionText;
use crate::page_regions::PageRegion;

#[must_use]
pub fn standing(regions: Vec<PageRegion>, labels: &[String]) -> Vec<PageRegion> {
    let hidden = |place: usize, region: &PageRegion| {
        regions.iter().enumerate().filter(|(other, _)| *other != place).any(|(other, against)| {
            if region.corners.map(f32::to_bits) == against.corners.map(f32::to_bits) {
                return region.sure < against.sure || (region.sure <= against.sure && other < place);
            }
            nested(region.label(labels), against.label(labels)) && held(&region.corners, &against.corners)
        })
    };
    let kept: Vec<bool> = regions.iter().enumerate().map(|(place, region)| !hidden(place, region)).collect();
    regions.into_iter().zip(kept).filter(|(_, kept)| *kept).map(|(region, _)| region).collect()
}

#[must_use]
pub fn every_region(regions: &[PageRegion], mut texts: Vec<RegionText>) -> Vec<RegionText> {
    let rank = |place: usize| regions.get(place).map(|region| region.rank);
    for place in 0..regions.len() {
        if texts.iter().any(|text| text.region == Some(place)) {
            continue;
        }
        let later = |text: &RegionText| text.region.is_some_and(|other| rank(other) > rank(place));
        let at = texts.iter().position(later).unwrap_or(texts.len());
        texts.insert(at, RegionText { region: Some(place), text: String::new() });
    }
    texts
}
