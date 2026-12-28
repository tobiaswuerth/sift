use sift_core::page_bounds::{CORNER_NUMBERS, PageBounds};
use sift_core::page_text::{held, nested};

const fn boxed(left: f32, top: f32, right: f32, bottom: f32) -> [f32; CORNER_NUMBERS] {
    [left, top, right, top, right, bottom, left, bottom]
}

const fn sides(left: f64, top: f64, right: f64, bottom: f64) -> PageBounds {
    PageBounds::of_sides([left, top, right, bottom])
}

#[test]
fn the_bounds_of_corners_reach_from_the_least_to_the_most_of_each_axis_whatever_their_order() {
    assert_eq!(CORNER_NUMBERS, 8);
    let slanted = PageBounds::of_corners(&[30.0, 5.0, 10.0, 8.0, 40.0, 25.0, 20.0, 1.0]);
    assert_eq!((slanted.size(), slanted.level()), (720.0, 13.0));
    assert_eq!((slanted.reaches(1.0), slanted.reaches(25.0)), (true, true));
    assert_eq!((slanted.reaches(0.5), slanted.reaches(25.5)), (false, false));
    assert_eq!(slanted.apart(&sides(10.0, 1.0, 40.0, 25.0)), 0.0);
}

#[test]
fn bounds_turned_inside_out_or_without_a_side_have_no_size() {
    let sizes =
        [sides(0.0, 0.0, 0.0, 9.0), sides(5.0, 0.0, 1.0, 9.0), sides(0.0, 9.0, 4.0, 2.0), sides(9.0, 9.0, 0.0, 0.0)];
    assert_eq!(sizes.map(|bounds| bounds.size()), [0.0; 4]);
}

#[test]
fn a_share_is_the_part_of_its_own_size_that_the_other_covers() {
    let own = sides(0.0, 0.0, 10.0, 10.0);
    let others = [
        sides(0.0, 0.0, 10.0, 10.0),
        sides(5.0, 0.0, 100.0, 100.0),
        sides(5.0, 5.0, 100.0, 100.0),
        sides(10.0, 0.0, 20.0, 10.0),
        sides(20.0, 20.0, 30.0, 30.0),
    ];
    assert_eq!(others.map(|other| own.share_in(&other)), [1.0, 0.5, 0.25, 0.0, 0.0]);
    let speck = sides(0.0, 0.0, 0.5, 0.5);
    assert_eq!(speck.share_in(&own), 0.25);
}

#[test]
fn the_distance_apart_is_the_gap_aside_and_the_gap_between_the_levels() {
    let own = sides(10.0, 10.0, 20.0, 20.0);
    let others = [
        sides(15.0, 15.0, 30.0, 30.0),
        sides(20.0, 10.0, 30.0, 20.0),
        sides(25.0, 10.0, 30.0, 20.0),
        sides(10.0, 27.0, 20.0, 30.0),
        sides(0.0, 0.0, 7.0, 6.0),
        sides(23.0, 0.0, 30.0, 2.0),
    ];
    assert_eq!(others.map(|other| own.apart(&other)), [0.0, 0.0, 5.0, 7.0, 7.0, 11.0]);
    assert_eq!(others.map(|other| other.apart(&own)), [0.0, 0.0, 5.0, 7.0, 7.0, 11.0]);
}

#[test]
fn a_region_is_held_by_a_larger_one_that_covers_at_least_three_fifths_of_it() {
    let own = boxed(0.0, 0.0, 10.0, 10.0);
    assert!(held(&own, &boxed(4.0, 0.0, 100.0, 100.0)));
    assert!(!held(&own, &boxed(4.5, 0.0, 100.0, 100.0)));
    assert!(!held(&own, &own));
    assert!(!held(&boxed(0.0, 0.0, 100.0, 100.0), &own));
    assert!(!held(&own, &boxed(20.0, 20.0, 90.0, 90.0)));
}

#[test]
fn only_a_formula_in_a_text_and_a_region_read_whole_in_its_own_kind_lie_nested() {
    let inline = "inline_formula";
    let held_by_one_of = ["text", "doc_title", "table", "a kind unknown"].map(|around| nested(inline, around));
    assert_eq!(held_by_one_of, [true; 4]);
    let pictures = ["image", "seal", "header_image", "footer_image", inline].map(|around| nested(inline, around));
    assert_eq!(pictures, [false; 5]);
    let whole = ["table", "chart", "display_formula"].map(|own| nested(own, own));
    assert_eq!(whole, [true; 3]);
    let apart = [("table", "chart"), ("text", "text"), ("image", "image"), ("text", inline)];
    assert_eq!(apart.map(|(own, around)| nested(own, around)), [false; 4]);
}
