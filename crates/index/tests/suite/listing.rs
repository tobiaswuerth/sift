use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_core::wire::Writer;
use sift_index::lex::{LexWriter, Marking, Row};
use sift_index::packed_places::PackedPlaces;
use sift_index::rows::{Span, Touched};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::spool::Spool;

use crate::lexicon::{key, row};
use crate::rig::{LEX_SPOOLS, LEX_TAGS, Rig, Tested};

fn terms_of(rig: &Rig, path: &str) -> Result<Vec<String>, Failure> {
    let (_, words) = rig.opened(path)?;
    let mut seen = Vec::new();
    words.starting(rig.io(), "", &mut |term| {
        seen.push(term.text.clone());
        true
    })?;
    Ok(seen)
}

#[test]
fn a_term_that_was_given_no_postings_is_left_out() -> Tested {
    let rig = Rig::new();
    let spool = |tag: &str| Spool::new(rig.files.as_ref(), PathBuf::from(format!("one.lex.{tag}")));
    let draft = rig.files.create(Path::new("one.lex"))?;
    let deadline = Deadline::within(rig.clock.as_ref(), std::time::Duration::from_secs(60));
    let mut writer = LexWriter::begin(draft, LEX_SPOOLS.map(spool), deadline)?;
    writer.row(&Span::default(), &Touched::default(), &key(0), Marking::Plain)?;
    writer.term("empty")?;
    writer.term("full")?;
    writer.posting(0, 5, PackedPlaces::default())?;
    writer.term("hollow")?;
    let mut keyed = writer.keyed()?;
    keyed.entry(&key(0), 0)?;
    keyed.finish()?;
    assert_eq!(terms_of(&rig, "one.lex")?, ["full"]);
    Ok(())
}

#[test]
fn every_part_of_a_word_index_is_written_once_with_or_without_words() -> Tested {
    let rig = Rig::new();
    for (name, rows) in [("bare", vec![row(0, 1, 0, &[])]), ("worded", vec![row(0, 1, 0, &[("alpha", 3)])])] {
        rig.lexed(name, rows)?;
        let again = format!("again-{name}");
        rig.written(&again, &rig.sections(name, &LEX_TAGS)?)?;
        assert_eq!(rig.files.length(Path::new(&again))?, rig.files.length(Path::new(name))?, "{name}");
    }
    Ok(())
}

#[test]
fn every_term_of_many_blocks_lists_its_own_rows() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let name = |number: u32| format!("term{number:04}-padding-padding");
    let rows: Vec<Row> = (0..600_u32).map(|number| row(0, number, number, &[(&name(number), 1)])).collect();
    rig.lexed("many.lex", rows)?;
    let (_, words) = rig.opened("many.lex")?;
    for number in 0..600_u32 {
        let list = words.list(io, &name(number))?.ok_or("list")?;
        assert_eq!(list.rows().collect::<Vec<_>>(), [number], "{number}");
    }
    Ok(())
}

fn alphabet() -> Result<(Rig, sift_index::words::Words), Failure> {
    let rig = Rig::new();
    let rows: Vec<Row> = ["car", "card", "care", "cat", "dog"]
        .iter()
        .zip(0..)
        .map(|(word, number)| row(0, 1, number, &[(word, 1)]))
        .collect();
    rig.lexed("words.lex", rows)?;
    let (_, words) = rig.opened("words.lex")?;
    Ok((rig, words))
}

#[test]
fn a_prefix_that_is_a_term_itself_is_visited_with_the_terms_it_starts() -> Tested {
    let (rig, words) = alphabet()?;
    let mut seen = Vec::new();
    words.starting(rig.io(), "car", &mut |term| {
        seen.push(term.text.clone());
        true
    })?;
    assert_eq!(seen, ["car", "card", "care"]);
    Ok(())
}

#[test]
fn the_terms_near_a_term_that_exists_are_centred_on_it() -> Tested {
    let (rig, words) = alphabet()?;
    let near = |word: &str, reach| -> Result<Vec<String>, Failure> {
        Ok(words.near(rig.io(), word, reach)?.into_iter().map(|term| term.text).collect())
    };
    assert_eq!(near("care", 1)?, ["card", "care"]);
    assert_eq!(near("care", 2)?, ["car", "card", "care", "cat"]);
    assert_eq!(near("cap", 1)?, ["car"]);
    Ok(())
}

fn replaced(sound: &[(String, Vec<u8>)], with: &[(&str, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    sound
        .iter()
        .map(|(tag, held)| {
            let bytes =
                with.iter().find(|(name, _)| name == tag).map_or_else(|| held.clone(), |(_, bytes)| bytes.clone());
            (tag.clone(), bytes)
        })
        .collect()
}

fn entry(held: u64, heads: u64, hits: u64) -> Vec<u8> {
    let mut terms = Writer::default();
    terms.number(0);
    terms.text("a");
    for number in [held, heads, hits] {
        terms.number(number);
    }
    terms.finish()
}

#[test]
fn a_list_must_match_both_the_count_of_its_term_and_the_bytes_it_holds() -> Tested {
    let rig = Rig::new();
    rig.lexed("one.lex", vec![row(0, 1, 0, &[("a", 5)])])?;
    let sound = rig.sections("one.lex", &LEX_TAGS)?;
    let cases = [
        ("more bytes than the heads tell", entry(1, 3, 4), vec![0, 0, 5], vec![0, 5, 1, 5]),
        ("a count that is not held", entry(2, 3, 2), vec![0, 0, 5], vec![0, 5]),
        ("sound", entry(1, 3, 2), vec![0, 0, 5], vec![0, 5]),
    ];
    for (case, terms, heads, hits) in cases {
        let path = format!("broken-{}", case.replace(' ', "-"));
        rig.written(&path, &replaced(&sound, &[("terms", terms), ("heads", heads), ("hits", hits)]))?;
        let read =
            rig.opened(&path).and_then(|(_, words)| words.list(rig.io(), "a")).map(|list| list.map(|held| held.held));
        let expected = if case == "sound" { Ok(Some(1)) } else { Err(Failure::Damaged(PathBuf::from(&path))) };
        assert_eq!(read, expected, "{case}");
    }
    Ok(())
}

#[test]
fn the_heads_of_the_term_blocks_must_rise_and_lie_inside_the_terms() -> Tested {
    let rig = Rig::new();
    rig.lexed("one.lex", vec![row(0, 1, 0, &[("a", 1)]), row(0, 1, 1, &[("b", 1)])])?;
    let sound = rig.sections("one.lex", &LEX_TAGS)?;
    let length =
        sound.iter().find(|(tag, _)| tag == "terms").map_or(0, |(_, held)| u64::try_from(held.len()).unwrap_or(0));
    let heads = |entries: &[(&str, u64)]| {
        let mut heads = Writer::default();
        for (first, start) in entries {
            heads.text(first);
            for number in [*start, 0, 0] {
                heads.number(number);
            }
        }
        heads.finish()
    };
    let cases = [
        ("rising", vec![("a", 0), ("b", 1)], true),
        ("the same first term twice", vec![("a", 0), ("a", 1)], false),
        ("the same start twice", vec![("a", 0), ("b", 0)], false),
        ("first terms falling", vec![("b", 0), ("a", 1)], false),
        ("starts falling", vec![("a", 1), ("b", 0)], false),
        ("a start at the end", vec![("a", length)], false),
        ("a start far beyond", vec![("a", length + 7)], false),
    ];
    for (case, entries, whole) in cases {
        let path = format!("heads-{}", case.replace(' ', "-"));
        rig.written(&path, &replaced(&sound, &[("term-heads", heads(&entries))]))?;
        let expected = (!whole).then(|| Failure::Damaged(PathBuf::from(&path)));
        assert_eq!(rig.opened(&path).err(), expected, "{case}");
    }
    Ok(())
}
