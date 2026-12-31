use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::time::Deadline;
use sift_sched::pool::{Pool, unbroken};
use sift_search::answer::{Answer, LACKING, Learned, Request, Scope};
use sift_search::{search, search_counted};
use sift_store::files::Files;
use sift_store::manifest::lex_name;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

use crate::phrase_contest::{Passage, drawn, modelled, of_classes, stored};
use crate::phrase_places::records;
use crate::words_broken::BROKEN_OFF;

type Tested = Result<(), Box<dyn std::error::Error>>;

const QUESTION: &str = "alpha beta";
const IN_RANGE: usize = 128;
const SIZE: usize = 1_000_000;
const MOST_READS: u64 = 32;
const BLOCK_OF_ENTRIES: usize = 32 << 10;

fn answered_in_turn(kit: &Kit, scopes: &[Scope], request: &Request) -> Result<Answer, Box<dyn std::error::Error>> {
    let one_after_another = Pool::start(0, Arc::clone(&kit.clock))?;
    let answer = search(&one_after_another, scopes, request, &Learned::default())?;
    one_after_another.close()?;
    Ok(answer)
}

fn assert_answered(kit: &Kit, scopes: &[Scope], request: &Request, expected: &BTreeSet<usize>) -> Tested {
    let together = search(&kit.pool, scopes, request, &Learned::default())?;
    let in_turn = answered_in_turn(kit, scopes, request)?;
    for answer in [together, in_turn] {
        assert_eq!(
            (&records(&answer), answer.partial),
            (expected, None),
            "{:?}, {:?}",
            request.queries,
            request.filter
        );
    }
    Ok(())
}

fn assert_scored(segments: &[Vec<Passage>], entries: u64) -> Tested {
    let kit = stored(segments)?;
    let one_after_another = Pool::start(0, Arc::clone(&kit.clock))?;
    let request = Request::one(QUESTION, SIZE);
    let counted = search_counted(&one_after_another, &kit.scopes(), &request, &Learned::default())?;
    assert_eq!(records(&counted.answer), modelled(segments, |_| true));
    assert_eq!((counted.counts.scored, counted.answer.partial), (entries, None));
    one_after_another.close()?;
    Ok(())
}

#[test]
fn a_segment_whose_rows_all_score_less_than_those_already_found_is_ranked_without_scoring_an_entry() -> Tested {
    assert_scored(&of_classes(&[2 * IN_RANGE, 2 * IN_RANGE, 2 * IN_RANGE], |segment, _| segment), 4 * 128)
}

#[test]
fn rows_that_several_segments_found_together_spare_the_later_segments_their_weaker_ranges() -> Tested {
    assert_scored(&of_classes(&[2 * IN_RANGE, 2 * IN_RANGE, 2 * IN_RANGE], |_, place| place / IN_RANGE), 8 * 128)
}

#[test]
fn words_over_several_segments_with_removed_rows_answer_as_a_model_that_reads_every_passage() -> Tested {
    let mut random = Seeded::new(7_641);
    for (count, each) in [(3, 330), (6, 70)] {
        let segments = drawn(&mut random, count, each);
        let kit = stored(&segments)?;
        for (query, filter) in [
            ("alpha gamma", None),
            ("alpha gamma -zulu", None),
            ("alpha gamma", Some("kind = note")),
            ("gamma beta -zulu", Some("kind = note")),
        ] {
            let request = Request { filter: filter.map(str::to_owned), ..Request::one(query, SIZE) };
            let expected = modelled(&segments, |passage| {
                (filter.is_none() || passage.note) && !(query.contains("-zulu") && passage.text.contains("zulu"))
            });
            assert_answered(&kit, &kit.scopes(), &request, &expected)?;
        }
    }
    Ok(())
}

#[test]
fn words_that_tie_at_the_edge_of_the_answer_are_taken_from_the_earlier_segments_first() -> Tested {
    for (counts, best) in [([150, 150, 150], None), ([90, 90, 90], None), ([150, 90, 150], Some(2))] {
        let segments = of_classes(&counts, |segment, place| if best == Some(segment) { 0 } else { 1 + place % 2 });
        let kit = stored(&segments)?;
        assert_answered(&kit, &kit.scopes(), &Request::one(QUESTION, SIZE), &modelled(&segments, |_| true))?;
    }
    Ok(())
}

#[test]
fn two_collections_whose_words_tie_at_the_edge_of_the_answer_are_taken_from_the_first_named_first() -> Tested {
    let segments = of_classes(&[150, 150], |_, _| 0);
    let mut kits = Vec::new();
    for one in segments.chunks(1) {
        kits.push(stored(one)?);
    }
    let scopes: Vec<Scope> = kits.iter().flat_map(Kit::scopes).collect();
    let first = kits.first().ok_or("a collection")?;
    assert_answered(first, &scopes, &Request::one(QUESTION, SIZE), &(0..200).collect())
}

#[test]
fn a_phrasing_whose_rows_score_high_takes_no_row_from_another_phrasing() -> Tested {
    let mut segments = of_classes(&[220, 220], |segment, _| 2 * segment);
    for passage in segments.iter_mut().skip(1).flatten() {
        passage.text = passage.text.replace(QUESTION, "gamma");
    }
    let kit = stored(&segments)?;
    let queries = vec![QUESTION.to_owned(), "gamma".to_owned()];
    let request = Request { queries, ..Request::one("", SIZE) };
    assert_answered(&kit, &kit.scopes(), &request, &(0..200).chain(220..420).collect())
}

const fn said(number: usize, class: usize, text: String) -> Passage {
    Passage { number, class, text, note: true, gone: false }
}

fn broken_late() -> Vec<Vec<Passage>> {
    let padded = |words: &str, count: usize| format!("{words}{}", " kelp".repeat(count));
    let by_turns = |number: usize, even: usize, odd: usize| if number.is_multiple_of(2) { even } else { odd };
    let (strong_and_weak, in_another_block) = (0..2 * IN_RANGE, 2 * IN_RANGE..3 * IN_RANGE);
    let mut first: Vec<Passage> =
        strong_and_weak.map(|number| said(number, 0, padded("alpha", by_turns(number, 4, 180)))).collect();
    first.extend(in_another_block.map(|number| said(number, 0, padded("alpha zeta", 179))));
    let between = (0..BLOCK_OF_ENTRIES / IN_RANGE).map(|word| format!("m{word}")).collect::<Vec<String>>().join(" ");
    first.extend((1_000..1_000 + IN_RANGE).map(|number| said(number, 0, format!("{between} n{number}"))));
    let later = (2_000..2_600).map(|number| said(number, number % 2, padded("zeta", by_turns(number, 120, 180))));
    vec![first, later.collect()]
}

#[test]
fn rows_of_a_segment_that_breaks_while_it_is_ranked_take_no_row_of_the_others_from_the_answer() -> Tested {
    let segments = broken_late();
    let kit = stored(&segments)?;
    let id = kit.collection.snapshot().manifest().segments.first().ok_or("a segment")?.id;
    let request = Request::one("alpha zeta", SIZE);
    let whole = records(&search(&kit.pool, &kit.scopes(), &request, &Learned::default())?);
    let without = modelled(segments.get(1..).ok_or("the later segment")?, |_| true);
    let one_after_another = Pool::start(0, Arc::clone(&kit.clock))?;
    let mut broken_in_ranking = 0;
    for reads in 0..MOST_READS {
        kit.files.faults.unwind_on_read(&lex_name(id), u64::MAX);
        let fresh = kit.again(&kit.files)?;
        fresh.files.faults.unwind_on_read(&lex_name(id), reads);
        let asked = || search(&one_after_another, &fresh.scopes(), &request, &Learned::default());
        let Ok(answer) = unbroken(asked) else { continue };
        let answer = answer?;
        if answer.partial.is_none() {
            assert_eq!(records(&answer), whole);
            break;
        }
        assert_eq!((records(&answer), answer.partial.as_deref()), (without.clone(), Some(BROKEN_OFF)), "{reads} reads");
        broken_in_ranking += 1;
    }
    one_after_another.close()?;
    assert_eq!(broken_in_ranking, 3);
    Ok(())
}

#[test]
fn quoted_text_of_the_others_is_not_ranked_again_when_a_segment_breaks() -> Tested {
    let segments = of_classes(&[2 * IN_RANGE, 2 * IN_RANGE], |_, _| 0);
    let kit = stored(&segments)?;
    let id = kit.collection.snapshot().manifest().segments.first().ok_or("a segment")?.id;
    let request = Request::one("\"alpha beta\"", SIZE);
    let one_after_another = Pool::start(0, Arc::clone(&kit.clock))?;
    let mut scored = Vec::new();
    for reads in 0..MOST_READS {
        kit.files.faults.unwind_on_read(&lex_name(id), u64::MAX);
        let fresh = kit.again(&kit.files)?;
        fresh.files.faults.unwind_on_read(&lex_name(id), reads);
        let asked = || search_counted(&one_after_another, &fresh.scopes(), &request, &Learned::default());
        let Ok(counted) = unbroken(asked) else { continue };
        let counted = counted?;
        if counted.answer.partial.is_none() {
            break;
        }
        assert_eq!(records(&counted.answer), modelled(segments.get(1..).ok_or("the later segment")?, |_| true));
        scored.push(counted.counts.scored);
    }
    one_after_another.close()?;
    scored.dedup();
    let the_other_alone = 2 * 256;
    let both_once = 4 * 256;
    assert_eq!(scored, [the_other_alone, both_once]);
    Ok(())
}

fn damage_the_entries(kit: &Kit, segment: usize) -> Tested {
    let id = kit.collection.snapshot().manifest().segments.get(segment).ok_or("a segment")?.id;
    let path = kit.collection.folder().join(lex_name(id));
    let bytes = kit.files.read(&path, 0, kit.files.length(&path)?, Deadline::never())?;
    let run = |six: &[u8]| matches!(six, [0, one, 1, two, 2, three] if one == two && two == three && *one > 0);
    kit.files.faults.damage(&path, bytes.windows(6).position(run).ok_or("the entries of a word")?);
    Ok(())
}

fn answered_with_damage(segments: &[Vec<Passage>], damaged: usize) -> Result<Answer, Box<dyn std::error::Error>> {
    let kit = stored(segments)?;
    damage_the_entries(&kit, damaged)?;
    let fresh = kit.again(&kit.files)?;
    answered_in_turn(&fresh, &fresh.scopes(), &Request::one(QUESTION, SIZE))
}

#[test]
fn damage_below_the_bar_is_not_read_and_the_answer_is_whole() -> Tested {
    let segments = of_classes(&[2 * IN_RANGE, 2 * IN_RANGE], |segment, _| segment);
    let answer = answered_with_damage(&segments, 1)?;
    assert_eq!((records(&answer), answer.partial), (modelled(&segments, |_| true), None));
    Ok(())
}

#[test]
fn damage_that_is_read_leaves_its_segment_out_and_the_answer_says_so() -> Tested {
    let told = Some(format!("kit {LACKING}"));
    let weaker_first = of_classes(&[2 * IN_RANGE, 2 * IN_RANGE], |segment, _| 1 - segment);
    let answer = answered_with_damage(&weaker_first, 0)?;
    assert_eq!((records(&answer), &answer.partial), ((2 * IN_RANGE..2 * IN_RANGE + 200).collect(), &told));
    let wanted_too = of_classes(&[100, 2 * IN_RANGE], |segment, _| segment);
    let left = answered_with_damage(&wanted_too, 1)?;
    assert_eq!((records(&left), &left.partial), ((0..100).collect(), &told));
    Ok(())
}
