use sift_infer::page_regions::{PageAnswer, PageFrame, PageRegion, USUAL_LEAST_SURE, page_regions};
use sift_infer::patches::Raster;
use sift_infer::stretching::stretched;

use crate::Tested;

const QUERIES: usize = 4;
const KINDS: usize = 3;
const BOX: [f32; 10] = [0.5, 0.5, 0.25, 0.25, 0.75, 0.25, 0.75, 0.75, 0.25, 0.75];

fn bytes(values: &[f32]) -> Vec<u8> {
    values.iter().map(|value| u8::try_from(sift_core::num::rounded(*value / 2.0)).unwrap_or(0)).collect()
}

#[test]
fn a_page_of_the_network_s_own_size_keeps_its_bytes_colour_by_colour() -> Tested {
    let pixels: Vec<u8> = (0_u8..48).map(|at| at.wrapping_mul(37).wrapping_add(11)).collect();
    let made = stretched(&Raster { height: 4, width: 4, pixels: &pixels }, 4, 1)?.pixels;
    let colour = |first: usize| pixels.iter().skip(first).step_by(3).map(|byte| f32::from(*byte)).collect::<Vec<f32>>();
    assert_eq!(made, [colour(0), colour(1), colour(2)].concat());
    Ok(())
}

#[test]
fn a_small_page_is_stretched_with_four_taps_and_its_edges_held() -> Tested {
    let pixels = [0, 10, 255, 100, 20, 0, 200, 30, 255, 250, 40, 0, 50, 90, 0, 150, 80, 255, 250, 70, 0, 255, 60, 255];
    let page = Raster { height: 2, width: 4, pixels: &pixels };
    let wanted = [
        8.0, 150.0, 244.0, 38.0, 182.0, 250.0, 67.0, 214.0, 255.0, 5.0, 21.0, 37.0, 50.0, 50.0, 50.0, 95.0, 79.0, 63.0,
        229.0, 128.0, 26.0, 128.0, 128.0, 128.0, 26.0, 128.0, 229.0,
    ];
    assert_eq!(stretched(&page, 3, 1)?.pixels, wanted);
    let red = [
        0.0, 56.0, 149.0, 221.0, 253.0, 0.0, 65.0, 159.0, 228.0, 253.0, 19.0, 86.0, 182.0, 244.0, 254.0, 40.0, 107.0,
        204.0, 255.0, 255.0, 49.0, 117.0, 215.0, 255.0, 255.0,
    ];
    assert_eq!(stretched(&page, 5, 1)?.pixels.get(..25), Some(red.as_slice()));
    Ok(())
}

#[test]
fn a_page_of_one_colour_stays_that_colour_and_a_page_without_pixels_is_dark() -> Tested {
    let pixels: Vec<u8> = (0..35).flat_map(|_| [10, 200, 37]).collect();
    let made = stretched(&Raster { height: 7, width: 5, pixels: &pixels }, 6, 1)?.pixels;
    let wanted: Vec<f32> = [10.0, 200.0, 37.0].iter().flat_map(|colour| [*colour; 36]).collect();
    assert_eq!(made, wanted);
    assert_eq!(stretched(&Raster { height: 0, width: 0, pixels: &[] }, 2, 1)?.pixels, [0.0; 12]);
    assert_eq!(bytes(&made).len(), 108);
    Ok(())
}

#[test]
fn each_row_of_a_page_is_read_once_however_many_taps_reach_it() -> Tested {
    let pixels: Vec<u8> = (0_u8..=255).cycle().take(12 * 5 * 3).collect();
    let read = |height: usize, side: usize, hands: usize| {
        let pixels = pixels.get(..height * 5 * 3).unwrap_or_default();
        stretched(&Raster { height, width: 5, pixels }, side, hands).map(|page| page.rows_crossed)
    };
    assert_eq!([read(12, 4, 1)?, read(12, 12, 1)?, read(2, 5, 1)?, read(12, 2, 1)?], [12, 12, 2, 8]);
    assert_eq!([read(12, 200, 1)?, read(12, 200, 2)?, read(12, 100, 2)?], [12, 16, 12]);
    Ok(())
}

#[test]
fn a_page_scaled_by_several_hands_is_the_one_a_single_hand_makes() -> Tested {
    let pixels: Vec<u8> = (0_u8..=250).cycle().take(90 * 41 * 3).collect();
    let page = Raster { height: 90, width: 41, pixels: &pixels };
    for side in [1, 100, 101, 320] {
        let alone = stretched(&page, side, 1)?.pixels;
        assert_eq!(alone.len(), side * side * 3);
        for hands in [2, 3, 8] {
            assert_eq!(stretched(&page, side, hands)?.pixels, alone);
        }
    }
    Ok(())
}

fn set(values: &mut [f32], at: usize, to: f32) {
    let Some(held) = values.get_mut(at) else { return };
    *held = to;
}

struct Made {
    logits: Vec<f32>,
    boxes: Vec<f32>,
    relative: Vec<f32>,
    successor: Vec<f32>,
}

impl Made {
    fn new() -> Self {
        let square = QUERIES * QUERIES;
        Self {
            logits: vec![-9.0; QUERIES * KINDS],
            boxes: BOX.repeat(QUERIES),
            relative: vec![0.0; square],
            successor: vec![-9.0; square],
        }
    }

    fn kept(mut self, query: usize, kind: usize, logit: f32) -> Self {
        set(&mut self.logits, query.saturating_mul(KINDS).saturating_add(kind), logit);
        self
    }

    fn follows(mut self, from: usize, to: usize, logit: f32) -> Self {
        set(&mut self.successor, from.saturating_mul(QUERIES).saturating_add(to), logit);
        self
    }

    fn before(mut self, one: usize, other: usize, logit: f32) -> Self {
        set(&mut self.relative, one.saturating_mul(QUERIES).saturating_add(other), logit);
        self
    }

    fn regions(&self) -> Vec<PageRegion> {
        let answer = PageAnswer {
            logits: &self.logits,
            boxes: &self.boxes,
            relative: &self.relative,
            successor: &self.successor,
        };
        page_regions(&answer, &PageFrame { kinds: KINDS, height: 200, width: 100, least_sure: USUAL_LEAST_SURE })
    }

    fn order(&self) -> Vec<[usize; 2]> {
        self.regions().iter().map(|region| [region.kind, region.rank]).collect()
    }
}

#[test]
fn what_is_kept_is_placed_on_the_page_and_a_box_kept_under_two_kinds_stands_twice() {
    let made = Made::new().kept(1, 0, 2.0).kept(1, 2, 0.5).kept(3, 1, 0.0).kept(2, 1, -0.1);
    let regions = made.regions();
    assert_eq!(made.order(), [[0, 0], [2, 0], [1, 1]]);
    let first = regions.first().map(|region| region.corners);
    assert_eq!(first, Some([25.0, 50.0, 75.0, 50.0, 75.0, 150.0, 25.0, 150.0]));
    let sure: Vec<f32> = regions.iter().map(|region| (region.sure * 1000.0).round()).collect();
    assert_eq!(sure, [881.0, 622.0, 500.0]);
    assert_eq!(Made::new().regions(), Vec::new());
}

#[test]
fn the_successions_give_the_order_and_a_circle_loses_its_weakest_link() {
    let chained = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).kept(3, 2, 1.0).follows(3, 0, 0.9).follows(0, 1, 0.8);
    assert_eq!(chained.order(), [[2, 0], [0, 1], [1, 2]]);
    let circled = chained.follows(1, 3, 0.3);
    assert_eq!(circled.order(), [[2, 0], [0, 1], [1, 2]]);
    let turned = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).follows(0, 1, 1.0).follows(1, 0, 2.0);
    assert_eq!(turned.order(), [[1, 0], [0, 1]]);
}

#[test]
fn among_boxes_that_are_free_the_one_most_before_the_others_comes_first() {
    let kept = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).kept(2, 2, 1.0);
    let joined = kept.follows(0, 2, 1.0).follows(1, 2, 1.0);
    assert_eq!(joined.order(), [[0, 0], [1, 1], [2, 2]]);
    let other = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).kept(2, 2, 1.0).follows(0, 2, 1.0).follows(1, 2, 1.0);
    assert_eq!(other.before(1, 0, 3.0).order(), [[1, 0], [0, 1], [2, 2]]);
    let first = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).kept(2, 2, 1.0).follows(0, 2, 1.0).follows(1, 2, 1.0);
    assert_eq!(first.before(0, 1, 3.0).order(), [[0, 0], [1, 1], [2, 2]]);
}

#[test]
fn boxes_that_nothing_links_are_ordered_by_how_many_stand_before_them() {
    let apart = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).kept(2, 2, 1.0);
    assert_eq!(apart.order(), [[0, 0], [1, 1], [2, 2]]);
    let voted = Made::new().kept(0, 0, 1.0).kept(1, 1, 1.0).kept(2, 2, 1.0);
    let voted = voted.before(1, 0, 4.0).before(2, 0, 4.0).before(2, 1, 4.0).before(0, 2, -4.0).before(0, 1, -4.0);
    assert_eq!(voted.before(1, 2, -4.0).order(), [[2, 0], [1, 1], [0, 2]]);
}
