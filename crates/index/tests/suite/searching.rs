use std::collections::BTreeMap;

use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_index::best::{Best, Found, Seeking, Wanted, best_read};
use sift_index::lex::Row;
use sift_index::rows::{Span, Touched};
use sift_index::words::{Survey, Words};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_testkit::reference::exhaustive;
use sift_testkit::seeded::Seeded;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, Tested};

pub(crate) fn best(
    io: Io<'_>,
    wanted: &[Wanted],
    barred: &RowSet,
    most: usize,
    late: &mut dyn FnMut() -> bool,
) -> Result<Best, Failure> {
    best_read(&Seeking { io, survey: &Survey::default() }, wanted, barred, most, late)
}

fn corpus(seeded: &mut Seeded, rows: u32) -> Vec<Row> {
    (0..rows)
        .map(|number| {
            let mut terms: BTreeMap<String, u8> = BTreeMap::new();
            for _ in 0..=seeded.below(6) {
                terms.insert(seeded.word().to_owned(), u8::try_from(seeded.below(255).saturating_add(1)).unwrap_or(1));
            }
            let listed: Vec<(&str, u8)> = terms.iter().map(|(term, impact)| (term.as_str(), *impact)).collect();
            Row {
                span: Span { content: number / 3, first_line: 1, last_line: 1, ..Span::default() },
                touched: Touched::default(),
                marked: false,
                ..row(0, 1, number, &listed)
            }
        })
        .collect()
}

fn wanted(words: &Words, rows: u32, io: Io<'_>, terms: &[&str]) -> Result<Vec<Wanted>, Failure> {
    let mut wanted = Vec::new();
    for term in terms {
        if let Some(list) = words.list(io, term)? {
            wanted.push(Wanted { list, rarity: rarity(u64::from(rows), u64::from(words.held(io, term)?)) });
        }
    }
    Ok(wanted)
}

fn pairs(found: &[Found]) -> Vec<(u32, u64)> {
    found.iter().map(|held| (held.row, held.score.to_bits())).collect()
}

#[test]
fn the_best_rows_equal_scoring_every_row() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let mut seeded = Seeded::new(5);
    for round in 0..40 {
        let rows = u32::try_from(1 + seeded.below(700))?;
        let path = format!("{round}.lex");
        rig.lexed(&path, corpus(&mut seeded, rows))?;
        let (_, words) = rig.opened(&path)?;
        let mut barred = RowSet::empty(rows);
        for _ in 0..seeded.below(40) {
            barred.insert(u32::try_from(seeded.below(u64::from(rows)))?);
        }
        for most in [0, 1, 3, 10, 1000] {
            let terms: Vec<&str> = (0..=seeded.below(3)).map(|_| seeded.word()).collect();
            let wanted = wanted(&words, rows, io, &terms)?;
            let found = best(io, &wanted, &barred, most, &mut || false)?;
            assert!(found.whole);
            assert_eq!(pairs(&found.found), pairs(&exhaustive(&wanted, &barred, most)), "round {round}, most {most}");
        }
    }
    Ok(())
}

#[test]
fn the_best_rows_are_found_without_scoring_every_range_and_a_late_search_says_so() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> =
        (0..1280_u32).map(|number| row(0, 1, number, &[("amber", if number / 128 == 7 { 200 } else { 10 })])).collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let wanted = wanted(&words, 1280, io, &["amber", "absent"])?;
    let barred = RowSet::empty(1280);
    let mut scored = 0;
    let found = best(io, &wanted, &barred, 3, &mut || {
        scored += 1;
        false
    })?;
    assert_eq!(found.found.iter().map(|held| held.row).collect::<Vec<_>>(), [896, 897, 898]);
    assert_eq!((scored, found.whole), (1, true));
    let mut calls = 0;
    let late = best(io, &wanted, &barred, 500, &mut || {
        calls += 1;
        calls > 2
    })?;
    assert_eq!((late.found.len(), late.whole), (256, false));
    assert!(pairs(&late.found).iter().all(|pair| pairs(&exhaustive(&wanted, &barred, 2000)).contains(pair)));
    let tied = best(io, &wanted, &barred, 130, &mut || false)?;
    assert_eq!(tied.found.iter().map(|held| held.row).collect::<Vec<_>>(), (896..1024).chain(0..2).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn hits_past_the_end_of_a_damaged_index_are_passed_over() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("sound.lex", vec![row(0, 1, 0, &[("a", 5)]), row(0, 1, 1, &[("a", 9)])])?;
    let sound = rig.sections("sound.lex", &LEX_TAGS)?;
    let odd: Vec<(String, Vec<u8>)> = sound
        .iter()
        .map(|(tag, held)| (tag.clone(), if tag == "hits" { vec![0, 5, 200, 9] } else { held.clone() }))
        .collect();
    rig.written("odd.lex", &odd)?;
    let (_, words) = rig.opened("odd.lex")?;
    let wanted = wanted(&words, 2, io, &["a"])?;
    let found = best(io, &wanted, &RowSet::empty(2), 10, &mut || false)?;
    assert_eq!(found.found.iter().map(|held| held.row).collect::<Vec<_>>(), [0]);
    assert!(found.whole);
    Ok(())
}

fn ranged(words: &Words, rows: u32, io: Io<'_>, terms: &[&str], survey: &Survey) -> Result<Vec<Wanted>, Failure> {
    let mut wanted = Vec::new();
    for term in terms {
        if let Some(list) = words.bounds(io, term, survey)? {
            wanted.push(Wanted { list, rarity: rarity(u64::from(rows), u64::from(words.held(io, term)?)) });
        }
    }
    Ok(wanted)
}

#[test]
fn the_best_rows_read_by_range_equal_scoring_every_row() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let mut seeded = Seeded::new(9);
    for round in 0..12 {
        let rows = u32::try_from(1 + seeded.below(700))?;
        let path = format!("ranged-{round}.lex");
        rig.lexed(&path, corpus(&mut seeded, rows))?;
        let (_, words) = rig.opened(&path)?;
        let mut barred = RowSet::empty(rows);
        for _ in 0..seeded.below(40) {
            barred.insert(u32::try_from(seeded.below(u64::from(rows)))?);
        }
        for most in [0, 1, 3, 10, 1000] {
            let terms: Vec<&str> = (0..=seeded.below(3)).map(|_| seeded.word()).collect();
            let full = wanted(&words, rows, io, &terms)?;
            let survey = Survey::default();
            let ranged = ranged(&words, rows, io, &terms, &survey)?;
            let found = best_read(&Seeking { io, survey: &survey }, &ranged, &barred, most, &mut || false)?;
            assert!(found.whole);
            assert_eq!(pairs(&found.found), pairs(&exhaustive(&full, &barred, most)), "round {round}, most {most}");
        }
    }
    Ok(())
}
