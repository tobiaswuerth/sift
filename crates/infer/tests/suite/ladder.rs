use sift_infer::session::Breakdown;
use sift_infer::session::padding::{Bounds, CallFilling, Padded, RowsShape, padded};
use sift_proto::lengths::RowLengths;
use sift_testkit::seeded::Seeded;

use crate::Tested;

const STEPPED: RowLengths = RowLengths { most: 512, step: 16, parts: 32 };

const fn exact() -> Bounds {
    Bounds { lengths: RowLengths::every(512), fewest: 8, known: 1_000, rows: 64, filled: None }
}

const fn filled(area: usize) -> Bounds {
    Bounds { lengths: STEPPED, filled: Some(CallFilling { area, steps: [64; 4] }), ..exact() }
}

fn rows_of(lengths: &[usize]) -> Vec<Vec<u32>> {
    (1_u32..).zip(lengths).map(|(id, length)| vec![id; *length]).collect()
}

fn row(padding: &Padded, at: usize) -> Option<&[i64]> {
    padding.ids.chunks_exact(padding.tokens).nth(at)
}

fn marked(padding: &Padded, at: usize) -> Option<usize> {
    let mask = padding.mask.chunks_exact(padding.tokens).nth(at)?;
    Some(mask.iter().filter(|present| **present == 1).count())
}

#[test]
fn a_route_that_takes_every_shape_gets_a_batch_of_its_own_rows_and_its_longest_row() -> Tested {
    let padding = padded(&rows_of(&[5, 37, 9, 20, 11]), exact())?;
    assert_eq!((padding.rows, padding.tokens), (5, 37));
    assert_eq!((padding.ids.len(), padding.mask.len()), (185, 185));
    let short = padded(&rows_of(&[3]), exact())?;
    assert_eq!((short.rows, short.tokens), (1, 8));
    Ok(())
}

#[test]
fn of_what_a_model_answers_for_a_filled_batch_the_rows_that_were_asked_are_kept() -> Tested {
    let answered: Vec<f32> = (0_u16..18).map(f32::from).collect();
    let filled = padded(&rows_of(&[5, 37, 9, 20, 11]), filled(6 * 48))?;
    assert_eq!((filled.asked, filled.rows), (5, 6));
    assert_eq!(filled.kept(3, &answered), answered.get(..15));
    let exact = padded(&rows_of(&[5, 37, 9, 20, 11, 6]), exact())?;
    assert_eq!(exact.kept(3, &answered), Some(answered.as_slice()));
    Ok(())
}

#[test]
fn an_answer_of_another_size_than_the_batch_that_was_sent_keeps_nothing() -> Tested {
    let answered: Vec<f32> = (0_u16..18).map(f32::from).collect();
    let filled = padded(&rows_of(&[5, 37, 9, 20, 11]), filled(6 * 48))?;
    assert_eq!(filled.kept(3, answered.get(..15).ok_or("fifteen values")?), None);
    assert_eq!(filled.kept(3, answered.get(..17).ok_or("seventeen values")?), None);
    assert_eq!(filled.kept(2, &answered), None);
    assert_eq!(filled.kept(usize::MAX, &answered), None);
    Ok(())
}

#[test]
fn a_route_prepared_for_each_shape_gets_a_call_of_full_rows_at_the_next_rung_filled_with_its_first_row() -> Tested {
    let padding = padded(&rows_of(&[5, 37, 9, 20, 11]), filled(6 * 48))?;
    assert_eq!((padding.rows, padding.tokens), (6, 48));
    assert_eq!((padding.ids.len(), padding.mask.len()), (288, 288));
    assert_eq!(row(&padding, 5), row(&padding, 0));
    assert_eq!(row(&padding, 1).map(|ids| ids.iter().filter(|id| **id == 2).count()), Some(37));
    let present: Vec<Option<usize>> = (0..6).map(|at| marked(&padding, at)).collect();
    assert_eq!(present, [Some(5), Some(37), Some(9), Some(20), Some(11), Some(5)]);
    Ok(())
}

#[test]
fn a_call_that_is_not_full_is_filled_up_to_a_whole_part_of_it() -> Tested {
    let parted = Bounds { rows: 20, filled: Some(CallFilling { area: 20 * 256, steps: [5, 10, 15, 20] }), ..filled(0) };
    let shapes = |tokens: usize| parted.shapes().into_iter().filter(move |shape| shape.tokens == tokens);
    assert_eq!(shapes(256).map(|shape| shape.rows).collect::<Vec<_>>(), [5, 10, 15, 20]);
    assert_eq!(shapes(448).map(|shape| shape.rows).collect::<Vec<_>>(), [5, 10, 11]);
    for (asked, rows) in [(1, 5), (5, 5), (6, 10), (19, 20), (20, 20)] {
        assert_eq!(padded(&rows_of(&vec![250; asked]), parted)?.rows, rows, "{asked}");
    }
    Ok(())
}

const SEARCHED: Bounds =
    Bounds { rows: 20, filled: Some(CallFilling { area: 2_560, steps: [1, 5, 20, 20] }), ..filled(0) };

#[test]
fn phrasings_go_together_in_as_few_calls_as_their_longest_row_allows() -> Tested {
    let cut = |lengths: &[usize]| -> Result<Vec<(usize, usize, usize)>, Breakdown> {
        let rows = rows_of(lengths);
        let parts = SEARCHED.parts(&rows).into_iter().map(|part| padded(part, SEARCHED));
        parts.map(|part| part.map(|part| (part.asked, part.rows, part.tokens))).collect()
    };
    assert_eq!(cut(&[9])?, [(1, 1, 16)]);
    assert_eq!(cut(&[9, 14, 12, 30, 7])?, [(5, 5, 32)]);
    assert_eq!(cut(&[9; 7])?, [(7, 20, 16)]);
    assert_eq!(cut(&[9; 25])?, [(20, 20, 16), (5, 5, 16)]);
    assert_eq!(cut(&[128; 20])?, [(20, 20, 128)]);
    assert_eq!(cut(&[200; 20])?, [(12, 12, 208), (8, 12, 208)]);
    assert_eq!(cut(&[9, 9, 9, 9, 9, 9, 500, 9])?, [(6, 20, 16), (2, 5, 512)]);
    Ok(())
}

#[test]
fn a_phrasing_that_fills_a_call_or_is_longer_than_one_goes_alone() -> Tested {
    let long = Bounds { lengths: RowLengths { most: 4_096, ..STEPPED }, ..SEARCHED };
    let cut = |lengths: &[usize]| -> Result<Vec<(usize, usize, usize)>, Breakdown> {
        let rows = rows_of(lengths);
        let parts = long.parts(&rows).into_iter().map(|part| padded(part, long));
        parts.map(|part| part.map(|part| (part.asked, part.rows, part.tokens))).collect()
    };
    assert_eq!(cut(&[1_280, 1_280, 1_281, 9])?, [(2, 2, 1_280), (1, 1, 1_344), (1, 1, 16)]);
    assert_eq!(cut(&[4_096, 4_096])?, [(1, 1, 4_096), (1, 1, 4_096)]);
    assert_eq!(cut(&[9, 3_000, 9])?, [(1, 1, 16), (1, 1, 3_072), (1, 1, 16)]);
    Ok(())
}

#[test]
fn rows_of_any_lengths_are_cut_in_their_order_into_calls_at_shapes_of_the_model() -> Tested {
    let shapes = SEARCHED.shapes();
    for seed in 0..200 {
        let mut seeded = Seeded::new(seed);
        let mut lengths = Vec::new();
        for _ in 0..seeded.below(30) {
            let most = [20, 130, 512].get(usize::try_from(seeded.below(3))?).copied().unwrap_or(1);
            lengths.push(usize::try_from(seeded.below(most))?.saturating_add(1));
        }
        let rows = rows_of(&lengths);
        let parts = SEARCHED.parts(&rows);
        assert_eq!(parts.concat(), rows, "{lengths:?}");
        for part in parts {
            let padding = padded(part, SEARCHED)?;
            let sent = RowsShape { rows: padding.rows, tokens: padding.tokens };
            assert!(shapes.contains(&sent), "{lengths:?} makes {sent:?}");
        }
    }
    Ok(())
}

#[test]
fn a_call_is_full_at_the_area_of_its_model_within_its_rows_and_never_loses_one_that_was_asked() -> Tested {
    for (asked, tokens, rows) in [(1, 512, 8), (8, 512, 8), (9, 512, 9), (3, 17, 64), (64, 64, 64), (2, 300, 13)] {
        let padding = padded(&rows_of(&vec![tokens; asked]), filled(4_096))?;
        assert_eq!((padding.rows, padding.asked), (rows, asked), "{asked} rows of {tokens}");
    }
    let small = padded(&rows_of(&[512]), filled(100))?;
    assert_eq!((small.rows, small.tokens), (1, 512));
    Ok(())
}

#[test]
fn every_sound_call_that_is_no_larger_than_full_is_run_at_one_of_the_shapes_of_its_model() -> Tested {
    for seed in 0..60 {
        let mut seeded = Seeded::new(seed);
        let mut small = |below: u64| usize::try_from(seeded.below(below)).unwrap_or(0).saturating_add(1);
        let (most, step, parts) = (small(700), small(6), small(6));
        let lengths = RowLengths { most: u32::try_from(most)?, step: 1 << step, parts: 1 << parts };
        let filling = CallFilling { area: small(3_000), steps: [1, 2, 3, 4].map(|times| times * small(20)) };
        let model =
            Bounds { lengths, fewest: small(8).min(most), known: 9_000, rows: small(64), filled: Some(filling) };
        let shapes = model.shapes();
        for tokens in 1..=most {
            let full = padded(&rows_of(&[tokens]), model)?;
            let padding = padded(&rows_of(&vec![tokens; full.rows]), model)?;
            let sent = RowsShape { rows: padding.rows, tokens: padding.tokens };
            assert!(shapes.contains(&sent) && full.rows == padding.rows, "{model:?}: {tokens} at {sent:?}");
        }
        let mut once = shapes.clone();
        once.dedup();
        assert_eq!(once, shapes);
    }
    Ok(())
}

#[test]
fn a_route_that_takes_every_shape_has_none_to_prepare_for() {
    assert_eq!(exact().shapes(), []);
    assert_eq!(filled(512).shapes().first(), Some(&RowsShape { rows: 32, tokens: 16 }));
}

#[test]
fn a_call_is_refused_for_the_same_rows_whether_it_is_filled_or_not() {
    for model in [exact(), filled(4_096)] {
        let empty = padded(&[vec![1], Vec::new()], model);
        assert!(matches!(empty, Err(Breakdown::Empty)), "{model:?}");
        let long = padded(&rows_of(&[513]), model);
        assert!(matches!(long, Err(Breakdown::Long { tokens: 513, most: 512 })), "{model:?}");
        let unknown = padded(&[vec![1, 1_000]], model);
        assert!(matches!(unknown, Err(Breakdown::Unknown { id: 1_000, known: 1_000 })), "{model:?}");
    }
}
