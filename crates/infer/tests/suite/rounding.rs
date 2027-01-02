use sift_infer::reader_engines::ReaderBoxes;
use sift_infer::rounding::Shapes;
use sift_infer::session::folding::FoldSizes;
use sift_testkit::seeded::Seeded;

const LADDERED: Shapes = Shapes::Laddered;
const EXACT: Shapes = Shapes::Exact;
const DRAWN: u64 = 400;

#[test]
fn a_size_rises_to_its_next_step_and_an_exact_one_stays() {
    let sizes = [0, 1, 127, 128, 129, 256, 257, 8_191, 8_192, usize::MAX];
    let tokens = [0, 128, 128, 128, 256, 256, 384, 8_192, 8_192, usize::MAX];
    let patches = [0, 256, 256, 256, 256, 256, 512, 8_192, 8_192, usize::MAX];
    assert_eq!(sizes.map(|size| LADDERED.tokens(size)), tokens);
    assert_eq!(sizes.map(|size| LADDERED.patches(size)), patches);
    assert_eq!([1, 2, 3, 4, 5, 9, 16, 17].map(|rows| LADDERED.rows(rows)), [1, 2, 4, 4, 8, 16, 16, 32]);
    assert_eq!(LADDERED.rows(usize::MAX), usize::MAX);
    assert_eq!(
        sizes.map(|size| [EXACT.tokens(size), EXACT.patches(size), EXACT.rows(size)]),
        sizes.map(|size| [size; 3])
    );
}

#[test]
fn rows_are_cut_into_powers_of_two_on_the_ladder_and_into_the_largest_parts_off_it() {
    let cases: [([usize; 2], &[usize], &[usize]); 7] = [
        ([13, 8], &[8, 4, 1], &[8, 5]),
        ([16, 8], &[8, 8], &[8, 8]),
        ([3, 4], &[2, 1], &[3]),
        ([7, 6], &[4, 2, 1], &[6, 1]),
        ([1, 1], &[1], &[1]),
        ([0, 8], &[], &[]),
        ([3, 0], &[1, 1, 1], &[1, 1, 1]),
    ];
    for ([rows, most], laddered, exact) in cases {
        assert_eq!(LADDERED.parts(rows, most), laddered, "{rows} of {most}");
        assert_eq!(EXACT.parts(rows, most), exact, "{rows} of {most}");
    }
}

fn below(seeded: &mut Seeded, most: u32) -> Result<u32, std::num::TryFromIntError> {
    u32::try_from(seeded.below(u64::from(most)))
}

#[test]
fn every_part_of_drawn_rows_holds_no_more_than_the_most_and_all_parts_hold_every_row() -> crate::Tested {
    let mut seeded = Seeded::new(802);
    for _ in 0..DRAWN {
        let (rows, most) = (usize::try_from(seeded.below(300))?, usize::try_from(seeded.below(40))?.max(1));
        for shapes in [LADDERED, EXACT] {
            let parts = shapes.parts(rows, most);
            assert_eq!(parts.iter().sum::<usize>(), rows);
            assert!(parts.iter().all(|part| (1..=most).contains(part)), "{rows} of {most}: {parts:?}");
        }
        assert!(LADDERED.parts(rows, most).iter().all(|part| part.is_power_of_two()), "{rows} of {most}");
    }
    Ok(())
}

#[test]
fn an_old_block_is_joined_to_the_length_that_the_longest_row_needs_with_one_place_more() {
    let fold = |length, padding, dropped| FoldSizes { length, padding, dropped };
    assert_eq!(FoldSizes::of(17, 320, EXACT), fold(321, 305, 1));
    assert_eq!(FoldSizes::of(337, 48, EXACT), fold(49, 1, 289));
    assert_eq!(FoldSizes::of(49, 48, EXACT), fold(49, 1, 1));
    assert_eq!(FoldSizes::of(17, 320, LADDERED), fold(384, 368, 1));
    assert_eq!(FoldSizes::of(400, 127, LADDERED), fold(128, 1, 273));
    assert_eq!(FoldSizes::of(400, 128, LADDERED), fold(256, 1, 145));
}

const READING: ReaderBoxes =
    ReaderBoxes { rows: 16, prompt_rows: 8, prompt: 1344, held: 5440, room: 16, pictures: 4, patches: 5120, block: 4 };
const DESCRIBING: ReaderBoxes =
    ReaderBoxes { rows: 2, prompt_rows: 2, prompt: 3144, held: 4168, room: 16, pictures: 1, patches: 12_100, block: 4 };

#[test]
fn the_boxes_of_the_ladder_are_wider_by_their_steps_alone() {
    let wider = ReaderBoxes { prompt: 1536, held: 5504, ..READING };
    assert_eq!(READING.laddered(), wider);
    assert_eq!(DESCRIBING.laddered(), ReaderBoxes { prompt: 3328, held: 4224, patches: 12_288, ..DESCRIBING });
    let brief = ReaderBoxes { held: 1344, ..READING };
    assert_eq!(brief.laddered(), ReaderBoxes { held: 1536, ..wider });
}

struct Spans {
    rows: Vec<usize>,
    length: usize,
}

fn assert_refill_stays_within(
    spans: &mut Spans,
    boxes: ReaderBoxes,
    seeded: &mut Seeded,
) -> Result<(), Box<dyn std::error::Error>> {
    let (most, room) = (usize::try_from(boxes.held)?, usize::try_from(boxes.room)?);
    let mut fresh = 0;
    for row in &mut spans.rows {
        *row = row.saturating_add(room);
        if *row > most || seeded.below(8) == 0 {
            *row = usize::try_from(below(seeded, boxes.prompt)?)?.saturating_add(1);
            fresh = fresh.max(LADDERED.tokens(*row));
        }
    }
    let joined = spans.length.saturating_add(room);
    let needed = spans.rows.iter().copied().max().unwrap_or(0).max(fresh);
    let FoldSizes { length, padding, dropped } = FoldSizes::of(joined, needed, LADDERED);
    let [prompt, held] = [boxes.laddered().prompt, boxes.laddered().held].map(usize::try_from);
    let (prompt, held) = (prompt?, held?);
    assert!(fresh <= prompt && length <= held, "{fresh} of {prompt}, {length} of {held}");
    assert!((1..=prompt).contains(&padding) && (1..=held).contains(&dropped), "{padding} and {dropped}");
    assert!(length > fresh, "{length} after {fresh}");
    assert_eq!(joined.saturating_add(padding), length.saturating_add(dropped));
    spans.length = length;
    Ok(())
}

#[test]
fn whatever_prompts_come_and_however_long_rows_grow_no_shape_leaves_the_boxes_of_the_ladder() -> crate::Tested {
    let mut seeded = Seeded::new(8_021);
    for boxes in [READING, DESCRIBING] {
        for _ in 0..4 {
            let mut spans = Spans { rows: vec![0; usize::try_from(boxes.rows)?], length: 1 };
            for _ in 0..DRAWN {
                assert_refill_stays_within(&mut spans, boxes, &mut seeded)?;
            }
        }
    }
    Ok(())
}

#[test]
fn every_drawn_side_that_fits_its_part_still_fits_it_once_it_is_rounded() -> crate::Tested {
    let mut seeded = Seeded::new(8_022);
    for boxes in [READING, DESCRIBING] {
        let wider = boxes.laddered();
        for _ in 0..DRAWN {
            let patches = usize::try_from(below(&mut seeded, boxes.patches)?)?.saturating_add(1);
            let prompt = usize::try_from(below(&mut seeded, boxes.prompt)?)?.saturating_add(1);
            assert!(LADDERED.patches(patches) <= usize::try_from(wider.patches)?, "{patches}");
            assert!(LADDERED.tokens(prompt) <= usize::try_from(wider.prompt)?, "{prompt}");
            let asked = usize::try_from(below(&mut seeded, 64)?)?;
            for most in [boxes.pictures, boxes.prompt_rows].map(usize::try_from) {
                let most = most?;
                assert!(LADDERED.parts(asked, most).into_iter().all(|rows| rows <= most), "{asked} of {most}");
            }
        }
    }
    Ok(())
}
