use sift_infer::lines::detected::TextLine;
use sift_infer::lines::region_texts::{RegionText, region_texts};
use sift_infer::lines::standing::standing;
use sift_infer::page_regions::PageRegion;
use sift_testkit::seeded::Seeded;

use crate::Tested;

const fn region([left, top, right, bottom]: [f32; 4], rank: usize, sure: f32) -> PageRegion {
    PageRegion { kind: 0, sure, corners: [left, top, right, top, right, bottom, left, bottom], rank }
}

const fn line([left, top, right, bottom]: [f64; 4]) -> TextLine {
    TextLine {
        bounds: [left, top, right, bottom],
        corners: [[left, top], [right, top], [right, bottom], [left, bottom]],
    }
}

fn placed(regions: &[PageRegion], lines: &[TextLine], texts: &str) -> Vec<RegionText> {
    let texts: Vec<String> = texts.split('|').map(str::to_owned).collect();
    region_texts(regions, lines, &texts)
}

fn said(region: Option<usize>, text: &str) -> RegionText {
    RegionText { region, text: text.to_owned() }
}

#[test]
fn regions_are_read_by_rank_and_their_lines_from_top_to_bottom_and_left_to_right() {
    let regions = [region([100.0, 0.0, 190.0, 100.0], 1, 0.9), region([0.0, 0.0, 90.0, 100.0], 0, 0.9)];
    let lines = [
        line([50.0, 42.0, 80.0, 52.0]),
        line([105.0, 10.0, 180.0, 20.0]),
        line([5.0, 60.0, 80.0, 70.0]),
        line([5.0, 40.0, 40.0, 50.0]),
        line([5.0, 20.0, 80.0, 30.0]),
    ];
    let made = placed(&regions, &lines, "right end|beside|below|left end|above");
    assert_eq!(made, [said(Some(1), "above\nleft end right end\nbelow"), said(Some(0), "beside")]);
}

#[test]
fn a_line_goes_to_the_smallest_region_that_holds_most_of_it() {
    let whole = region([0.0, 0.0, 200.0, 200.0], 0, 0.9);
    let inner = region([0.0, 0.0, 100.0, 50.0], 1, 0.6);
    let held = |regions: &[PageRegion], bounds: [f64; 4]| {
        placed(regions, &[line(bounds)], "word").first().and_then(|text| text.region)
    };
    assert_eq!(held(&[whole.clone(), inner.clone()], [40.0, 10.0, 140.0, 20.0]), Some(1));
    assert_eq!(held(&[whole, inner.clone()], [41.0, 10.0, 141.0, 20.0]), Some(0));
    let twin = |rank: usize, sure: f32| region([0.0, 0.0, 100.0, 50.0], rank, sure);
    assert_eq!(held(&[inner.clone(), twin(2, 0.7)], [10.0, 10.0, 50.0, 20.0]), Some(1));
    assert_eq!(held(&[twin(2, 0.6), inner], [10.0, 10.0, 50.0, 20.0]), Some(1));
    let sides = [region([0.0, 0.0, 100.0, 50.0], 1, 0.9), region([100.0, 0.0, 200.0, 50.0], 0, 0.9)];
    assert_eq!([held(&sides, [45.0, 10.0, 145.0, 20.0]), held(&sides, [55.0, 10.0, 155.0, 20.0])], [Some(0), Some(1)]);
    assert_eq!(held(&sides, [50.0, 10.0, 150.0, 20.0]), Some(1));
    assert_eq!(held(&sides, [90.0, 45.0, 98.0, 145.0]), Some(0));
}

#[test]
fn a_line_no_region_holds_is_written_beside_the_nearest_one() {
    let regions = [region([0.0, 20.0, 100.0, 60.0], 0, 0.9), region([120.0, 20.0, 220.0, 60.0], 1, 0.9)];
    let over = line([0.0, 5.0, 40.0, 15.0]);
    let under = line([0.0, 65.0, 40.0, 75.0]);
    let within = [line([5.0, 30.0, 90.0, 40.0]), line([125.0, 30.0, 210.0, 40.0])];
    let [first, second] = within;
    let made = placed(&regions, &[under, second, first, over], "under|two|one|over");
    assert_eq!(made, [said(None, "over"), said(Some(0), "one"), said(None, "under"), said(Some(1), "two")]);
    let far = placed(&regions, &[line([240.0, 50.0, 260.0, 58.0]), first, second], "aside|one|two");
    assert_eq!(far, [said(Some(0), "one"), said(Some(1), "two"), said(None, "aside")]);
    let corner = placed(&regions, &[line([104.0, 62.0, 112.0, 70.0]), first, second], "nook|one|two");
    assert_eq!(corner, [said(Some(0), "one"), said(None, "nook"), said(Some(1), "two")]);
    assert_eq!(placed(&[], &[under, over], "under|over"), [said(None, "over\nunder")]);
}

#[test]
fn rows_are_told_apart_along_the_slope_of_the_longest_line() {
    let regions = [region([0.0, 0.0, 400.0, 200.0], 0, 0.9)];
    let sloped = |slope: f64, left: f64, right: f64, top: f64| {
        let at = |along: f64| slope.mul_add(along, top);
        let corners = [[left, at(left)], [right, at(right)], [right, at(right) + 10.0], [left, at(left) + 10.0]];
        TextLine { bounds: [left, at(left).min(at(right)), right, at(left).max(at(right)) + 10.0], corners }
    };
    let slanted = |left: f64, right: f64, top: f64| sloped(0.05, left, right, top);
    let lines = [
        slanted(300.0, 390.0, 10.0),
        slanted(5.0, 380.0, 24.0),
        slanted(5.0, 290.0, 10.0),
        sloped(-0.5, 5.0, 45.0, 51.75),
    ];
    assert_eq!(placed(&regions, &lines, "end|second|start|third"), [said(Some(0), "start end\nsecond\nthird")]);
    let raised =
        |top: f64| placed(&regions, &[line([5.0, 50.0, 90.0, 60.0]), line([95.0, top, 120.0, top + 6.0])], "word|sign");
    assert_eq!([raised(47.0), raised(46.9)], [[said(Some(0), "word sign")], [said(Some(0), "sign\nword")]]);
    let empty =
        TextLine { bounds: [5.0, 80.0, 6.0, 90.0], corners: [[5.0, 80.0], [5.0, 80.0], [5.0, 90.0], [5.0, 90.0]] };
    assert_eq!(placed(&regions, &[empty], "bar"), [said(Some(0), "bar")]);
}

#[test]
fn a_line_without_text_leaves_no_trace() {
    let regions = [region([0.0, 0.0, 100.0, 50.0], 0, 0.9), region([0.0, 60.0, 100.0, 90.0], 1, 0.9)];
    let lines = [line([5.0, 10.0, 90.0, 20.0]), line([5.0, 30.0, 90.0, 40.0]), line([5.0, 65.0, 90.0, 75.0])];
    assert_eq!(placed(&regions, &lines, "|kept|"), [said(Some(0), "kept")]);
}

#[test]
fn every_word_read_is_written_once_wherever_it_lies() -> Tested {
    let mut seeded = Seeded::new(59);
    for _ in 0..100 {
        let mut place = |most: u64| u16::try_from(seeded.below(most));
        let mut regions = Vec::new();
        for rank in 0..usize::from(place(6)?) {
            let [left, top, width, height] = [place(300)?, place(300)?, place(200)?, place(100)?].map(f32::from);
            regions.push(region([left, top, left + width, top + height], rank, 0.7));
        }
        let mut lines = Vec::new();
        for _ in 0..place(20)? {
            let [left, top, width, height] = [place(400)?, place(400)?, place(150)?, place(20)?].map(f64::from);
            lines.push(line([left, top, left + width, top + height + 1.0]));
        }
        let texts: Vec<String> = (0..lines.len()).map(|number| format!("word{number}")).collect();
        let made = region_texts(&regions, &lines, &texts);
        let mut written: Vec<&str> = made.iter().flat_map(|text| text.text.split_whitespace()).collect();
        let mut wanted: Vec<&str> = texts.iter().map(String::as_str).collect();
        written.sort_unstable();
        wanted.sort_unstable();
        assert_eq!(written, wanted);
        let read: Vec<usize> = made.iter().filter_map(|text| text.region).collect();
        assert!(read.is_sorted_by(|one, other| one < other), "{read:?}");
    }
    Ok(())
}

#[test]
fn of_two_regions_on_the_same_corners_the_surer_stands_and_the_first_of_equals() {
    let same = [0.0, 0.0, 90.0, 100.0];
    let labels = ["text".to_owned()];
    let ranks =
        |regions: Vec<PageRegion>| standing(regions, &labels).into_iter().map(|region| region.rank).collect::<Vec<_>>();
    assert_eq!(ranks(vec![region(same, 0, 0.5), region(same, 1, 0.9)]), [1]);
    assert_eq!(ranks(vec![region(same, 0, 0.9), region(same, 1, 0.5)]), [0]);
    assert_eq!(ranks(vec![region(same, 0, 0.7), region(same, 1, 0.7)]), [0]);
}
