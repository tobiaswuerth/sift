use std::cmp::Reverse;

use sift_index::cluster::dot;
use sift_index::sketch::{Hint, Sketches};
use sift_index::vectors::code;
use sift_testkit::seeded::Seeded;

use crate::rig::Tested;
use crate::vectors::unit;

const WIDTHS: [usize; 4] = [128, 256, 384, 1_024];
const MANY: usize = 2_000;
const FINGERPRINT: u64 = 4_297_953_066_758_954_606;

fn coded(seeded: &mut Seeded, width: usize) -> Vec<i8> {
    code(&unit(seeded, width))
}

fn bytes(code: &[i8]) -> Vec<u8> {
    code.iter().map(|value| value.cast_unsigned()).collect()
}

fn generated(seeded: &mut Seeded, count: usize, width: usize) -> Vec<u8> {
    (0..count).flat_map(|_| bytes(&coded(seeded, width))).collect()
}

fn hinted(sketches: &Sketches, count: usize, asked: &[i8]) -> Vec<Hint> {
    sketches.hints(&(0..count), &sketches.aim(asked))
}

fn likeliest_first(mut hints: Vec<Hint>) -> Vec<usize> {
    hints.sort_by_key(|hint| (Reverse(hint.likeness), hint.cluster));
    hints.iter().filter_map(|hint| usize::try_from(hint.cluster).ok()).collect()
}

fn likenesses(hints: &[Hint]) -> Vec<u16> {
    hints.iter().map(|hint| hint.likeness).collect()
}

fn clusters(hints: &[Hint]) -> Vec<u32> {
    hints.iter().map(|hint| hint.cluster).collect()
}

#[test]
fn the_sketches_of_the_same_centres_tell_the_same_likeness_twice() {
    let mut seeded = Seeded::new(801);
    let centres = generated(&mut seeded, 300, 256);
    let asked = coded(&mut seeded, 256);
    let once = hinted(&Sketches::of(&centres, 256), 300, &asked);
    let again = hinted(&Sketches::of(&centres, 256), 300, &asked);
    let mut different = likenesses(&once);
    different.sort_unstable();
    different.dedup();
    assert_eq!((once.len(), &once), (300, &again));
    assert!(different.len() > 20, "{different:?}");
}

#[test]
fn the_likeness_of_fixed_centres_to_a_fixed_question_is_the_same_on_every_system() {
    let value = |place: usize, step: usize| (place * step % 97).to_le_bytes()[0].wrapping_sub(48);
    let centres: Vec<u8> = (0..50 * 200).map(|place| value(place + place / 200 * 11, 37)).collect();
    let asked: Vec<i8> = (0..200).map(|place| value(place, 53).cast_signed()).collect();
    let hints = hinted(&Sketches::of(&centres, 200), 50, &asked);
    let print =
        hints.iter().fold(0_u64, |sum, hint| sum.wrapping_mul(1_000_003).wrapping_add(u64::from(hint.likeness)));
    assert_eq!((hints.len(), print), (50, FINGERPRINT));
}

#[test]
fn the_centres_nearest_a_question_are_among_the_likeliest_by_sketch() {
    let mut seeded = Seeded::new(802);
    for width in WIDTHS {
        let centres = generated(&mut seeded, MANY, width);
        let sketches = Sketches::of(&centres, width);
        for question in 0..5 {
            let asked = coded(&mut seeded, width);
            let code = bytes(&asked);
            let mut nearest: Vec<(Reverse<i32>, usize)> =
                centres.chunks(width).map(|centre| Reverse(dot(&code, centre))).zip(0..).collect();
            nearest.sort_unstable();
            let likely = likeliest_first(hinted(&sketches, MANY, &asked));
            let first: Vec<usize> = likely.into_iter().take(200).collect();
            let missed: Vec<usize> =
                nearest.iter().take(10).map(|near| near.1).filter(|place| !first.contains(place)).collect();
            assert_eq!(missed, Vec::<usize>::new(), "width {width}, question {question}");
        }
    }
}

#[test]
fn a_question_equal_to_a_centre_ranks_that_centre_among_the_first() {
    let mut seeded = Seeded::new(803);
    for width in WIDTHS {
        let centres = generated(&mut seeded, MANY, width);
        let sketches = Sketches::of(&centres, width);
        for place in [0, 777, MANY - 1] {
            let asked: Vec<i8> =
                centres.chunks(width).nth(place).into_iter().flatten().map(|byte| byte.cast_signed()).collect();
            let likely = likeliest_first(hinted(&sketches, MANY, &asked));
            let first: Vec<usize> = likely.into_iter().take(5).collect();
            assert!(first.contains(&place), "width {width}, centre {place}: {first:?}");
        }
    }
}

#[test]
fn a_blank_centre_has_no_hint_and_moves_no_likeness_of_the_others() {
    let mut seeded = Seeded::new(804);
    let sound = generated(&mut seeded, 3, 128);
    let asked = coded(&mut seeded, 128);
    let blank = [0_u8; 128];
    let mut centres = Vec::new();
    for centre in sound.chunks(128) {
        centres.extend_from_slice(centre);
        centres.extend_from_slice(&blank);
    }
    centres.truncate(5 * 128);
    let among = hinted(&Sketches::of(&centres, 128), 5, &asked);
    let alone = hinted(&Sketches::of(&sound, 128), 3, &asked);
    assert_eq!(clusters(&among), [0, 2, 4]);
    assert_eq!(likenesses(&among), likenesses(&alone));
}

#[test]
fn the_likeness_of_a_file_of_one_centre_is_the_full_comparison() -> Tested {
    let mut seeded = Seeded::new(805);
    for width in [100, 128, 130, 384] {
        let centre = generated(&mut seeded, 1, width);
        let sketches = Sketches::of(&centre, width);
        for _ in 0..5 {
            let asked = coded(&mut seeded, width);
            let whole = i64::from(dot(&bytes(&asked), &centre));
            let expected = 4_096_i64.saturating_add(whole.saturating_mul(4).div_euclid(i64::try_from(width)?));
            let told = u16::try_from(expected.clamp(0, 8_191))?;
            let hints = hinted(&sketches, 1, &asked);
            assert_eq!((clusters(&hints), likenesses(&hints)), (vec![0], vec![told]), "width {width}");
        }
    }
    Ok(())
}

#[test]
fn the_last_value_of_a_width_that_is_no_multiple_of_128_counts() {
    for width in [100, 130] {
        let ending = |value: u8, last: u8| -> Vec<u8> {
            std::iter::repeat_n(value, width).take(width.saturating_sub(1)).chain([last]).collect()
        };
        let centres: Vec<u8> = [-100_i8, 0, 100].iter().flat_map(|last| ending(1, last.cast_unsigned())).collect();
        let asked: Vec<i8> = ending(0, 127).into_iter().map(u8::cast_signed).collect();
        let told = likenesses(&hinted(&Sketches::of(&centres, width), 3, &asked));
        assert!(told.is_sorted_by(|one, other| one < other) && told.len() == 3, "width {width}: {told:?}");
    }
}

#[test]
fn a_question_is_read_as_wide_as_the_centres_are() {
    let mut seeded = Seeded::new(806);
    let centres = generated(&mut seeded, 40, 130);
    let sketches = Sketches::of(&centres, 130);
    let asked = coded(&mut seeded, 130);
    let short: Vec<i8> = asked.iter().copied().take(60).collect();
    let mut padded = short.clone();
    padded.resize(130, 0);
    let longer = [asked.as_slice(), &[127; 130]].concat();
    assert_eq!(hinted(&sketches, 40, &short), hinted(&sketches, 40, &padded));
    assert_eq!(hinted(&sketches, 40, &longer), hinted(&sketches, 40, &asked));
    assert_ne!(hinted(&sketches, 40, &short), hinted(&sketches, 40, &asked));
}

#[test]
fn hints_of_some_clusters_are_those_of_all_at_their_places() -> Tested {
    let mut seeded = Seeded::new(807);
    let sketches = Sketches::of(&generated(&mut seeded, 9, 384), 384);
    let aim = sketches.aim(&coded(&mut seeded, 384));
    let all = sketches.hints(&(0..9), &aim);
    assert_eq!(clusters(&all), (0..9).collect::<Vec<u32>>());
    assert_eq!(sketches.hints(&(3..7), &aim), all.get(3..7).ok_or("four")?);
    assert_eq!(sketches.hints(&(9..12), &aim), []);
    assert_eq!(sketches.hints(&(6..12), &aim), all.get(6..9).ok_or("three")?);
    Ok(())
}
