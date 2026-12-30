use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use sift_core::rows::RowSet;
use sift_core::time::Deadline;
use sift_core::wire::Writer;
use sift_index::lex::Row;
use sift_index::rows::{Span, Touched};
use sift_index::wording::{Weighted, Wording};
use sift_index::words::InRange;
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};

use crate::rig::{LEX_TAGS, Rig, Tested, lex_path, segment};

pub(crate) fn key(number: u32) -> [u8; 16] {
    let mut key = [0; 16];
    key.iter_mut().zip(number.to_le_bytes()).for_each(|(slot, byte)| *slot = byte);
    key
}

pub(crate) fn row(content: u32, line: u32, number: u32, terms: &[(&str, u8)]) -> Row {
    Row {
        span: Span {
            content,
            first_line: line,
            last_line: line.saturating_add(1),
            from: line % 7,
            to: line.saturating_mul(2),
        },
        touched: Touched::default(),
        key: key(number),
        terms: Wording::of(
            terms
                .iter()
                .map(|(text, impact)| Weighted { text: (*text).to_owned(), impact: *impact, places: BTreeSet::new() })
                .collect(),
        ),
        marked: false,
    }
}

fn rows() -> Vec<Row> {
    let mut rows =
        vec![row(0, 1, 0, &[("alpha", 9), ("beta", 3)]), row(0, 3, 1, &[("beta", 200)]), row(1, 1, 2, &[("gamma", 1)])];
    rows.extend((0..300_u32).map(|number| {
        row(
            (number / 100).saturating_add(2),
            number,
            number.saturating_add(3),
            &[("alpha", u8::try_from(number % 250).map_or(1, |impact| impact.saturating_add(1)))],
        )
    }));
    rows
}

#[test]
fn marked_rows_are_stored_and_kept_beside_the_rows() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let mut held = rows();
    held.get_mut(1).ok_or("row")?.marked = true;
    held.get_mut(300).ok_or("row")?.marked = true;
    rig.lexed("marked.lex", held)?;
    let (table, _) = rig.opened("marked.lex")?;
    assert_eq!(table.marked().count(), 2);
    assert!(!table.marked().contains(0));
    let keyed = table.keyed(io, 0..303)?;
    assert_eq!(keyed.first().map(|row| row.marked), Some(false));
    assert_eq!(keyed.get(1).map(|row| row.marked), Some(true));
    assert_eq!(table.entry(io, 300)?.map(|row| row.marked), Some(true));
    assert_eq!(table.entry(io, 2)?.map(|row| row.marked), Some(false));
    Ok(())
}

#[test]
fn a_damaged_marked_rows_section_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    let mut held = rows();
    held.get_mut(0).ok_or("row")?.marked = true;
    rig.lexed("marked.lex", held)?;
    let sound = rig.sections("marked.lex", &LEX_TAGS)?;
    let mut stray = RowSet::empty(303).encode();
    stray.push(0);
    let cases = [("short", vec![0]), ("wrong rows", RowSet::empty(2).encode()), ("stray", stray)];
    for (case, bytes) in cases {
        let mut sections = sound.clone();
        sections.push(("marked-rows".to_owned(), bytes));
        let path = format!("broken-marked-{}.lex", case.replace(' ', "-"));
        rig.written(&path, &sections)?;
        assert_eq!(rig.opened(&path).err(), Some(Failure::Damaged(PathBuf::from(&path))), "{case}");
    }
    Ok(())
}

#[test]
fn a_word_index_lists_its_rows_and_terms() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("one.lex", rows())?;
    let (table, words) = rig.opened("one.lex")?;
    assert_eq!(table.count(), 303);
    assert_eq!(table.span(io, 1)?, Some(Span { content: 0, first_line: 3, last_line: 4, from: 3, to: 6 }));
    assert_eq!(table.span(io, 303)?, None);
    let spans: Vec<_> = [0, 1, 3, 9].into_iter().map(|content| table.rows_of(io, content)).collect::<Result<_, _>>()?;
    assert_eq!(spans, [0..2, 2..3, 103..203, 303..303]);
    let held = |word| words.held(io, word);
    assert_eq!((held("alpha")?, held("beta")?, held("gamma")?, held("delta")?), (301, 2, 1, 0));
    assert_eq!(words.list(io, "delta")?.map(|list| list.held), None);
    let beta = words.list(io, "beta")?.ok_or("beta")?;
    assert_eq!(beta.rows().collect::<Vec<_>>(), [0, 1]);
    assert_eq!(beta.heads.iter().map(|head| (head.range, head.most)).collect::<Vec<_>>(), [(0, 200)]);
    assert_eq!(
        beta.heads.iter().flat_map(|head| beta.hits(head)).collect::<Vec<_>>(),
        [InRange { offset: 0, impact: 3 }, InRange { offset: 1, impact: 200 }]
    );
    let alpha = words.list(io, "alpha")?.ok_or("alpha")?;
    assert_eq!(alpha.rows().collect::<Vec<_>>(), std::iter::once(0).chain(3..303).collect::<Vec<_>>());
    assert_eq!(
        alpha.heads.iter().map(|head| (head.range, head.most)).collect::<Vec<_>>(),
        [(0, 125), (1, 250), (2, 50)]
    );
    rig.lexed("none.lex", Vec::new())?;
    let (none, nothing) = rig.opened("none.lex")?;
    assert_eq!((none.count(), nothing.held(io, "alpha")?), (0, 0));
    Ok(())
}

#[test]
fn keys_find_their_rows_and_terms_are_listed_in_order() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("one.lex", rows())?;
    let (table, words) = rig.opened("one.lex")?;
    assert_eq!(table.keys().find(io, &key(7))?, Some(7));
    assert_eq!(table.keys().find(io, &key(302))?, Some(302));
    assert_eq!(table.keys().find(io, &key(303))?, None);
    assert_eq!(table.keys().find(io, &[0xff; 16])?, None);
    let mut seen = Vec::new();
    words.starting(io, "", &mut |term| {
        seen.push(term.text.clone());
        true
    })?;
    assert_eq!(seen, ["alpha", "beta", "gamma"]);
    let mut stopped = Vec::new();
    words.starting(io, "b", &mut |term| {
        stopped.push(term.text.clone());
        true
    })?;
    assert_eq!(stopped, ["beta"]);
    let near: Vec<String> = words.near(io, "bet", 1)?.into_iter().map(|term| term.text).collect();
    assert_eq!(near, ["alpha", "beta"]);
    let mut terms = words.terms();
    let mut listed = Vec::new();
    while let Some(term) = terms.peek(io)?.map(|term| term.text.clone()) {
        assert_eq!(terms.take("nothing"), None);
        listed.push(terms.take(&term).map(|taken| taken.held));
    }
    assert_eq!(listed, [Some(301), Some(2), Some(1)]);
    Ok(())
}

#[test]
fn many_terms_span_blocks_and_stay_findable() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> = (0..600_u32)
        .map(|number| row(0, number, number, &[(&format!("term{number:04}-padding-padding"), 1)]))
        .collect();
    rig.lexed("many.lex", rows)?;
    let (_, words) = rig.opened("many.lex")?;
    for number in [0_u32, 1, 299, 300, 599] {
        assert_eq!(words.held(io, &format!("term{number:04}-padding-padding"))?, 1, "{number}");
    }
    assert_eq!(words.held(io, "term0300")?, 0);
    let mut count = 0;
    words.starting(io, "term", &mut |_| {
        count += 1;
        count < 450
    })?;
    assert_eq!(count, 450);
    let mut all = words.terms();
    let mut total = 0;
    while let Some(text) = all.peek(io)?.map(|term| term.text.clone()) {
        all.take(&text);
        total += 1;
    }
    assert_eq!(total, 600);
    assert_eq!(words.near(io, "term0300-pad", 3)?.len(), 6);
    Ok(())
}

fn lex_file(count: u64, rows: &[u8], terms: &[u8]) -> Vec<u8> {
    let mut counted = Writer::default();
    counted.number(count);
    packed(&[
        Tagged { tag: "counts", bytes: &counted.finish() },
        Tagged { tag: "rows", bytes: rows },
        Tagged { tag: "terms", bytes: terms },
        Tagged { tag: "row-heads", bytes: &[] },
        Tagged { tag: "term-heads", bytes: &[] },
    ])
    .bytes
}

#[test]
fn a_word_index_whose_lists_do_not_hold_is_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("one.lex", rows())?;
    let sound = rig.sections("one.lex", &LEX_TAGS)?;
    let with = |tag: &str, bytes: Vec<u8>| -> Vec<(String, Vec<u8>)> {
        sound
            .iter()
            .map(|(name, held)| (name.clone(), if name == tag { bytes.clone() } else { held.clone() }))
            .collect()
    };
    let cases = [
        ("short rows", with("rows", vec![0; 35])),
        ("stray rows", with("rows", [whole_of(&sound, "rows"), vec![0]].concat())),
        ("stray heads", with("row-heads", vec![0; 3])),
        ("cut term heads", with("term-heads", vec![0x80])),
        ("counts", with("counts", vec![0x80])),
        ("more than the count of rows", with("counts", [whole_of(&sound, "counts"), vec![0]].concat())),
        ("missing keys", sound.iter().filter(|(tag, _)| tag != "by-key").cloned().collect()),
    ];
    for (case, sections) in cases {
        let path = format!("broken-{}", case.replace(' ', "-"));
        rig.written(&path, &sections)?;
        assert_eq!(rig.opened(&path).err(), Some(Failure::Damaged(PathBuf::from(&path))), "{case}");
    }
    let bare = lex_file(0, &[], &[]);
    rig.files.write(std::path::Path::new("bare"), &bare)?;
    assert_eq!(rig.opened("bare").err(), Some(Failure::Damaged(PathBuf::from("bare"))));
    Ok(())
}

fn whole_of(sound: &[(String, Vec<u8>)], wanted: &str) -> Vec<u8> {
    sound.iter().find(|(tag, _)| tag == wanted).map_or_else(Vec::new, |(_, held)| held.clone())
}

#[test]
fn lists_that_do_not_add_up_are_damaged_when_read() -> Tested {
    let rig = Rig::new();
    rig.lexed("one.lex", rows())?;
    let sound = rig.sections("one.lex", &LEX_TAGS)?;
    let cases = [
        ("hits too short", "hits", vec![0; 3]),
        ("heads repeated", "heads", vec![0, 0, 5, 0, 0, 5, 1, 0, 5]),
        ("heads miscounted", "heads", vec![0, 1, 5, 1, 0, 5, 2, 0, 5]),
        ("heads cut", "heads", vec![0; 1]),
    ];
    for (case, tag, bytes) in cases {
        let path = format!("broken-{}", case.replace(' ', "-"));
        let sections: Vec<(String, Vec<u8>)> = sound
            .iter()
            .map(|(name, held)| (name.clone(), if name == tag { splice(held, &bytes) } else { held.clone() }))
            .collect();
        rig.written(&path, &sections)?;
        let read = rig.opened(&path).and_then(|(_, words)| words.list(rig.io(), "alpha"));
        assert_eq!(read.err(), Some(Failure::Damaged(PathBuf::from(&path))), "{case}");
    }
    Ok(())
}

fn splice(held: &[u8], front: &[u8]) -> Vec<u8> {
    let tail = held.get(front.len()..).unwrap_or_default();
    if front.len() < 9 { front.to_vec() } else { [front, tail].concat() }
}

fn terms_of(entries: &[(u64, &str)]) -> Vec<u8> {
    let mut terms = Writer::default();
    for (shared, rest) in entries {
        terms.number(*shared);
        terms.text(rest);
        terms.number(1);
        terms.number(0);
        terms.number(0);
    }
    terms.finish()
}

#[test]
fn terms_that_are_out_of_order_or_do_not_start_their_block_are_damaged() -> Tested {
    let rig = Rig::new();
    let cases = [
        ("descending", "a", "b", vec![(0, "a"), (0, "")]),
        ("inside a character", "\u{e9}", "\u{e9}z", vec![(0, "\u{e9}"), (1, "\u{e9}")]),
        ("wrong first term", "a", "a", vec![(0, "b")]),
        ("repeated", "a", "b", vec![(0, "a"), (0, "a")]),
    ];
    for (case, term, lookup, entries) in cases {
        let path = format!("{case}.lex");
        rig.lexed(&path, vec![row(0, 1, 0, &[(term, 1)])])?;
        let sound = rig.sections(&path, &LEX_TAGS)?;
        let broken: Vec<(String, Vec<u8>)> = sound
            .iter()
            .map(|(tag, held)| (tag.clone(), if tag == "terms" { terms_of(&entries) } else { held.clone() }))
            .collect();
        rig.written(&format!("broken-{path}"), &broken)?;
        let (_, words) = rig.opened(&format!("broken-{path}"))?;
        let read = words.held(rig.io(), lookup);
        let refused = Failure::Damaged(PathBuf::from(format!("broken-{path}")));
        assert_eq!(read, Err(refused.clone()), "{case}");
        assert_eq!(words.starting(rig.io(), lookup, &mut |_| true), Err(refused), "{case}");
    }
    Ok(())
}

#[test]
fn words_whose_block_could_not_be_read_in_time_are_listed_from_there_on_the_next_time() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["alpha beta gamma"])?;
    let (_, words) = rig.opened(&lex_path(made.id).to_string_lossy())?;
    let mut terms = words.terms();
    let passed = Deadline::within(rig.clock.as_ref(), Duration::ZERO);
    let late = terms.peek(Io { deadline: passed, ..rig.io() }).map(|term| term.map(|term| term.text.clone()));
    assert!(matches!(late, Err(Failure::Late(_))), "{late:?}");
    assert_eq!(terms.peek(rig.io())?.map(|term| term.text.as_str()), Some("alpha"));
    Ok(())
}
