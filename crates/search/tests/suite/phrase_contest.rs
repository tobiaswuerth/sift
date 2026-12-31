use std::collections::BTreeSet;
use std::fmt::Write;

use sift_core::num::far;
use sift_search::answer::{Answer, Learned, Request};
use sift_search::search;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

use crate::buried::one_segment_of;
use crate::phrase_places::{records, written};
use crate::phrase_work::segmented;

type Tested = Result<(), Box<dyn std::error::Error>>;

const ANSWERED: usize = 200;
const PADS: [usize; 3] = [4, 24, 60];
const PHRASE_PARTS: [&str; 3] = ["alpha", "beta", "gamma"];
const ONE_PHRASE_ROUNDS: usize = 0;
const EITHER_PHRASE_ROUNDS: usize = 1;

fn asked(kit: &Kit, request: &Request) -> Result<Answer, Box<dyn std::error::Error>> {
    Ok(search(&kit.pool, &kit.scopes(), request, &Learned::default())?)
}

fn answered(kit: &Kit, query: &str, phrase_checks: u32) -> Result<Answer, Box<dyn std::error::Error>> {
    asked(kit, &Request { phrase_checks, ..Request::one(query, 1_000_000) })
}

pub(crate) struct Passage {
    pub(crate) number: usize,
    pub(crate) class: usize,
    pub(crate) text: String,
    pub(crate) note: bool,
    pub(crate) gone: bool,
}

fn ordered(random: &mut Seeded) -> Vec<&'static str> {
    let mut words = PHRASE_PARTS.to_vec();
    for last in (1..words.len()).rev() {
        let drawn = random.below(u64::try_from(last).unwrap_or(0).saturating_add(1));
        words.swap(last, far(drawn));
    }
    words
}

pub(crate) fn drawn(random: &mut Seeded, segments: usize, count: usize) -> Vec<Vec<Passage>> {
    let mut numbers = 0_usize..;
    let mut passage = |number: usize| {
        let class = far(random.below(3));
        let mut words = ordered(random);
        words.extend(std::iter::repeat_n("kelp", PADS.get(class).copied().unwrap_or_default()));
        if random.below(5) == 0 {
            words.pop();
            words.push("zulu");
        }
        let gone = random.below(12) == 0;
        Passage { number, class, text: words.join(" "), note: !number.is_multiple_of(3), gone }
    };
    (0..segments).map(|_| numbers.by_ref().take(count).map(&mut passage).collect()).collect()
}

pub(crate) fn stored(segments: &[Vec<Passage>]) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (segment, passages) in segments.iter().enumerate() {
        let (mut kept, mut gone) = (String::new(), String::new());
        for passage in passages {
            let file = if passage.gone { &mut gone } else { &mut kept };
            let kind = if passage.note { "note" } else { "memo" };
            let (number, text) = (passage.number, &passage.text);
            writeln!(file, "{{\"id\": \"r{number}\", \"kind\": \"{kind}\", \"text\": \"{text}\"}}")?;
        }
        kit.tree.put(&format!("part{segment}.jsonl"), &kept);
        kit.tree.put(&format!("gone{segment}.jsonl"), &gone);
        one_segment_of(&kit, passages.len())?;
    }
    for segment in 0..segments.len() {
        kit.tree.remove(&format!("gone{segment}.jsonl"));
    }
    one_segment_of(&kit, 1)?;
    let dead: u32 = kit.collection.snapshot().parts().iter().map(|part| part.dead.count()).sum();
    let removed = segments.iter().flatten().filter(|passage| passage.gone).count();
    assert_eq!((kit.collection.snapshot().parts().len(), far(u64::from(dead))), (segments.len(), removed));
    Ok(kit)
}

pub(crate) fn modelled(segments: &[Vec<Passage>], met: impl Fn(&Passage) -> bool) -> BTreeSet<usize> {
    let mut held: Vec<(usize, usize)> = segments
        .iter()
        .flatten()
        .filter(|passage| !passage.gone && met(passage))
        .map(|passage| (passage.class, passage.number))
        .collect();
    held.sort_unstable();
    held.into_iter().take(ANSWERED).map(|(_, number)| number).collect()
}

fn phrase(random: &mut Seeded) -> String {
    let mut words = ordered(random);
    words.truncate(far(random.below(2)).saturating_add(2));
    words.join(" ")
}

fn assert_phrases_answered(first_round: usize) -> Tested {
    let mut random = Seeded::new(7_801);
    let segments = drawn(&mut random, 3, 330);
    let kit = stored(&segments)?;
    let rounds: Vec<(String, BTreeSet<usize>)> = (0..8)
        .map(|round| {
            let (one, other) = (phrase(&mut random), phrase(&mut random));
            let query = if round % 2 == 0 { format!("\"{one}\"") } else { format!("\"{one}\" OR \"{other}\"") };
            let expected = modelled(&segments, |passage| {
                written(&passage.text, &one) || (round % 2 == 1 && written(&passage.text, &other))
            });
            (query, expected)
        })
        .collect();
    let full = rounds.iter().filter(|(_, expected)| expected.len() == ANSWERED).count();
    assert!(full > 3, "{full}");
    for (query, expected) in rounds.iter().skip(first_round).step_by(2) {
        for checks in [0, 64, 4_096] {
            let answer = answered(&kit, query, checks)?;
            assert_eq!((records(&answer), answer.partial), (expected.clone(), None), "{query}, {checks}");
        }
    }
    Ok(())
}

#[test]
fn quoted_phrases_over_several_segments_with_removed_rows_answer_as_a_model_that_reads_every_passage() -> Tested {
    assert_phrases_answered(ONE_PHRASE_ROUNDS)
}

#[test]
fn either_of_two_quoted_phrases_over_several_segments_with_removed_rows_answers_as_a_model_that_reads_every_passage()
-> Tested {
    assert_phrases_answered(EITHER_PHRASE_ROUNDS)
}

#[test]
fn a_quoted_phrase_with_a_filter_and_a_word_left_out_answers_only_the_passages_that_pass_all_three() -> Tested {
    let mut random = Seeded::new(7_802);
    let segments = drawn(&mut random, 3, 200);
    let kit = stored(&segments)?;
    let expected = modelled(&segments, |passage| {
        passage.note && !passage.text.contains("zulu") && written(&passage.text, "alpha beta")
    });
    assert!(expected.len() > 80, "{}", expected.len());
    for phrase_checks in [0, 4_096] {
        let filter = Some("kind = note".to_owned());
        let request = Request { phrase_checks, filter, ..Request::one("\"alpha beta\" -zulu", 1_000_000) };
        let answer = asked(&kit, &request)?;
        assert_eq!((records(&answer), answer.partial), (expected.clone(), None), "{phrase_checks}");
    }
    Ok(())
}

pub(crate) fn of_classes(counts: &[usize], class: impl Fn(usize, usize) -> usize) -> Vec<Vec<Passage>> {
    let mut numbers = 0_usize..;
    counts
        .iter()
        .enumerate()
        .map(|(segment, count)| {
            let passage = |(place, number): (usize, usize)| {
                let class = class(segment, place);
                let pad = " kelp".repeat(PADS.get(class).copied().unwrap_or_default());
                Passage { number, class, text: format!("alpha beta{pad}"), note: true, gone: false }
            };
            numbers.by_ref().take(*count).enumerate().map(|one| passage((one.0, one.1))).collect()
        })
        .collect()
}

fn assert_tied(counts: &[usize], class: impl Fn(usize, usize) -> usize) -> Result<(), Box<dyn std::error::Error>> {
    let segments = of_classes(counts, class);
    let kit = stored(&segments)?;
    for checks in [0, 4_096] {
        let answer = answered(&kit, "\"alpha beta\"", checks)?;
        assert_eq!(records(&answer), modelled(&segments, |_| true), "{counts:?}, {checks}");
    }
    Ok(())
}

#[test]
fn passages_of_equal_score_at_the_edge_of_the_answer_are_taken_from_the_earlier_segments_first() -> Tested {
    assert_tied(&[150, 150], |_, _| 0)?;
    assert_tied(&[90, 90, 90], |_, _| 0)?;
    assert_tied(&[150, 150], |_, place| place % 2)?;
    assert_tied(&[90, 90, 90], |segment, place| if segment == 2 { 0 } else { 1 + place % 2 })
}

#[test]
fn a_word_on_both_sides_of_an_or_answers_the_passages_of_either_side_in_every_segment() -> Tested {
    let one = ["alpha beta", "gamma beta", "beta gamma", "beta delta"].map(str::to_owned).to_vec();
    let two = ["beta alpha", "alpha beta gamma", "gamma delta", "beta gamma alpha"].map(str::to_owned).to_vec();
    let kit = segmented(&[one, two])?;
    for checks in [0, 4_096] {
        let answer = answered(&kit, "\"alpha beta\" OR \"beta gamma\"", checks)?;
        assert_eq!(records(&answer), BTreeSet::from([0, 2, 5, 7]), "{checks}");
    }
    Ok(())
}

#[test]
fn a_phrase_whose_rarest_word_one_segment_lacks_is_answered_from_the_others() -> Tested {
    let common = (0..40).map(|number| format!("alpha beta n{number}")).collect();
    let rare = ["zebra beta", "beta zebra", "alpha beta", "beta alpha"].map(str::to_owned).to_vec();
    let kit = segmented(&[common, rare])?;
    for checks in [0, 4_096] {
        assert_eq!(records(&answered(&kit, "\"zebra beta\"", checks)?), BTreeSet::from([40]), "{checks}");
        let either = answered(&kit, "\"zebra beta\" OR \"beta zebra\"", checks)?;
        assert_eq!(records(&either), BTreeSet::from([40, 41]), "{checks}");
    }
    Ok(())
}

#[test]
fn two_quoted_phrasings_each_fill_their_own_answer_from_the_same_segments() -> Tested {
    let row = |number: usize| {
        if number.is_multiple_of(2) { "alpha beta".to_owned() } else { format!("gamma delta{}", " kelp".repeat(20)) }
    };
    let segments = [110, 110].map(|count| (0..count).map(row).collect::<Vec<String>>());
    let kit = segmented(&segments)?;
    let queries = vec!["\"alpha beta\"".to_owned(), "\"gamma delta\"".to_owned()];
    let answer = asked(&kit, &Request { queries, ..Request::one("", 1_000_000) })?;
    let of = |phrasing: u32| answer.hits.iter().filter(|hit| hit.phrasings == [phrasing]).count();
    assert_eq!((answer.hits.len(), of(0), of(1), answer.partial.as_deref()), (220, 110, 110, None));
    Ok(())
}

#[test]
fn a_segment_that_runs_dry_is_asked_again_before_a_passage_of_lower_score_is_read() -> Tested {
    let pad = |count: usize| format!("foobar ba z{}", " kelp".repeat(count));
    let failing = (0..100).map(|_| "foo-\nbar ba-\nz".to_owned());
    let strong: Vec<String> = failing.chain((0..250).map(|_| pad(12))).collect();
    let weak: Vec<String> = (0..250).map(|_| pad(60)).collect();
    let kit = segmented(&[strong, weak])?;
    for checks in [0, 4_096] {
        let answer = answered(&kit, "\"foobar ba z\"", checks)?;
        assert_eq!((records(&answer), answer.partial), ((100..300).collect(), None), "{checks}");
    }
    Ok(())
}
