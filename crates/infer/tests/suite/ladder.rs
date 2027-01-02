use sift_infer::rounding::Shapes;
use sift_infer::session::Breakdown;
use sift_infer::session::padding::{Bounds, Padded, TOKEN_STEP, padded, rung};

use crate::Tested;

const RUNGS: [usize; 14] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128];

const fn bounds(shapes: Shapes) -> Bounds {
    Bounds { most: 512, fewest: 8, known: 1_000, rows: 64, area: usize::MAX, shapes }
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
    let padding = padded(&rows_of(&[5, 37, 9, 20, 11]), bounds(Shapes::Exact))?;
    assert_eq!((padding.rows, padding.tokens), (5, 37));
    assert_eq!((padding.ids.len(), padding.mask.len()), (185, 185));
    let short = padded(&rows_of(&[3]), bounds(Shapes::Exact))?;
    assert_eq!((short.rows, short.tokens), (1, 8));
    Ok(())
}

#[test]
fn a_route_that_prepares_for_each_shape_gets_the_next_rung_of_rows_and_the_next_step_of_tokens() -> Tested {
    let padding = padded(&rows_of(&[5, 37, 9, 20, 11]), bounds(Shapes::Laddered))?;
    assert_eq!((padding.rows, padding.tokens), (6, 2 * TOKEN_STEP));
    assert_eq!((padding.ids.len(), padding.mask.len()), (384, 384));
    assert_eq!(row(&padding, 5), row(&padding, 0));
    assert_eq!(row(&padding, 1).map(|ids| ids.iter().filter(|id| **id == 2).count()), Some(37));
    let present: Vec<Option<usize>> = (0..6).map(|at| marked(&padding, at)).collect();
    assert_eq!(present, [Some(5), Some(37), Some(9), Some(20), Some(11), Some(5)]);
    Ok(())
}

#[test]
fn a_batch_that_stands_on_a_rung_and_a_step_is_left_as_it_is() -> Tested {
    for rows in [1_usize, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64] {
        let lengths = vec![TOKEN_STEP * 3; rows];
        let padding = padded(&rows_of(&lengths), bounds(Shapes::Laddered))?;
        assert_eq!((padding.rows, padding.tokens), (rows, TOKEN_STEP * 3), "{rows} rows");
    }
    Ok(())
}

#[test]
fn the_rungs_are_the_powers_of_two_and_the_numbers_half_way_between_them() {
    for rows in 1_usize..=128 {
        let wanted = RUNGS.iter().copied().find(|rung| *rung >= rows);
        assert_eq!(Some(rung(rows)), wanted, "{rows} rows");
    }
    assert_eq!(rung(0), 0);
}

#[test]
fn the_ladder_never_passes_the_rows_and_the_tokens_a_model_takes() -> Tested {
    let tight = Bounds { most: 120, fewest: 8, known: 1_000, rows: 50, area: usize::MAX, shapes: Shapes::Laddered };
    let padding = padded(&rows_of(&vec![100; 50]), tight)?;
    assert_eq!((padding.rows, padding.tokens), (50, 120));
    let beyond = padded(&rows_of(&vec![120; 51]), tight)?;
    assert_eq!((beyond.rows, beyond.tokens), (51, 120));
    let under = padded(&rows_of(&vec![97; 33]), tight)?;
    assert_eq!((under.rows, under.tokens), (48, 120));
    Ok(())
}

#[test]
fn a_laddered_batch_refuses_what_an_exact_one_refuses() {
    for shapes in [Shapes::Exact, Shapes::Laddered] {
        let empty = padded(&[vec![1], Vec::new()], bounds(shapes));
        assert!(matches!(empty, Err(Breakdown::Empty)), "{shapes:?}");
        let long = padded(&rows_of(&[513]), bounds(shapes));
        assert!(matches!(long, Err(Breakdown::Long { tokens: 513, most: 512 })), "{shapes:?}");
        let unknown = padded(&[vec![1, 1_000]], bounds(shapes));
        assert!(matches!(unknown, Err(Breakdown::Unknown { id: 1_000, known: 1_000 })), "{shapes:?}");
    }
}

#[test]
fn of_what_a_model_answers_for_a_filled_batch_the_rows_that_were_asked_are_kept() -> Tested {
    let answered: Vec<f32> = (0_u16..18).map(f32::from).collect();
    let filled = padded(&rows_of(&[5, 37, 9, 20, 11]), bounds(Shapes::Laddered))?;
    assert_eq!((filled.asked, filled.rows), (5, 6));
    assert_eq!(filled.kept(3, &answered), answered.get(..15));
    let exact = padded(&rows_of(&[5, 37, 9, 20, 11, 6]), bounds(Shapes::Exact))?;
    assert_eq!(exact.kept(3, &answered), Some(answered.as_slice()));
    Ok(())
}

#[test]
fn an_answer_of_another_size_than_the_batch_that_was_sent_keeps_nothing() -> Tested {
    let answered: Vec<f32> = (0_u16..18).map(f32::from).collect();
    let filled = padded(&rows_of(&[5, 37, 9, 20, 11]), bounds(Shapes::Laddered))?;
    assert_eq!(filled.kept(3, answered.get(..15).ok_or("fifteen values")?), None);
    assert_eq!(filled.kept(3, answered.get(..17).ok_or("seventeen values")?), None);
    assert_eq!(filled.kept(2, &answered), None);
    assert_eq!(filled.kept(usize::MAX, &answered), None);
    Ok(())
}

#[test]
fn a_long_row_steps_by_a_sixteenth_of_its_power_of_two_so_that_long_rows_make_few_shapes() -> Tested {
    let roomy = Bounds { most: 8_192, fewest: 8, known: 1_000, rows: 64, area: usize::MAX, shapes: Shapes::Laddered };
    let stepped = [
        [1, 32],
        [32, 32],
        [33, 64],
        [512, 512],
        [513, 576],
        [1_024, 1_024],
        [1_025, 1_152],
        [5_000, 5_120],
        [8_192, 8_192],
    ];
    for [longest, wanted] in stepped {
        assert_eq!(padded(&rows_of(&[longest]), roomy)?.tokens, wanted, "{longest} tokens");
    }
    let tight = Bounds { most: 5_100, ..roomy };
    assert_eq!(padded(&rows_of(&[5_000]), tight)?.tokens, 5_100);
    Ok(())
}

#[test]
fn the_lone_lengths_are_those_that_one_row_is_sent_in_and_no_others() -> Tested {
    for (most, fewest) in [(1, 1), (31, 8), (32, 1), (33, 8), (700, 64), (4_096, 8)] {
        let model = Bounds { most, fewest, known: 9_000, rows: 1, area: usize::MAX, shapes: Shapes::Laddered };
        let sent = |tokens: usize| padded(&rows_of(&[tokens]), model).map(|padding| padding.tokens);
        let mut met = (1..=most).map(sent).collect::<Result<Vec<usize>, Breakdown>>()?;
        met.dedup();
        assert_eq!(model.lone_lengths(), met, "{most}");
    }
    Ok(())
}

#[test]
fn a_route_that_takes_every_shape_has_no_lone_lengths_to_meet() {
    assert_eq!(bounds(Shapes::Exact).lone_lengths(), Vec::<usize>::new());
    assert_eq!(bounds(Shapes::Laddered).lone_lengths().first(), Some(&TOKEN_STEP));
}
