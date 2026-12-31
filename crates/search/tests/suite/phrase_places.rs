use std::collections::BTreeSet;
use std::fmt::Write;
use std::ops::Range;

use sift_core::num::far;
use sift_core::query::holds;
use sift_core::words::{level, sequence, unbroken};
use sift_search::answer::{Answer, Learned, Request};
use sift_search::search;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

use crate::buried::one_segment_of;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY_ROW: usize = 2_000;
const CHECKS: [u32; 4] = [0, 5, 100, 4_096];
const BODY_WORDS: [&str; 13] = [
    "alpha",
    "beta",
    "gamma",
    "al-\npha",
    "be-\nta",
    "H\u{2082}O\u{2082}",
    "h2o",
    "m\u{b2}",
    "o2",
    "fooBar",
    "foo",
    "bar",
    "a",
];
const HEADING_WORDS: [&str; 7] = ["alpha", "beta", "gamma", "H\u{2082}O", "m\u{b2}", "fooBar", "a"];
const PHRASE_WORDS: [&str; 14] =
    ["alpha", "beta", "gamma", "al", "pha", "h2", "o2", "h2o", "h2o2", "m2", "foo", "bar", "foobar", "a"];

pub(crate) fn recorded(texts: &[String]) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let mut rows = String::new();
    for (number, text) in texts.iter().enumerate() {
        let kind = if number % 3 == 0 { "memo" } else { "note" };
        let text = text.replace('\n', "\\n");
        writeln!(rows, "{{\"id\": \"r{number}\", \"kind\": \"{kind}\", \"text\": \"{text}\"}}")?;
    }
    kit.tree.put("rows.jsonl", &rows);
    one_segment_of(&kit, EVERY_ROW)?;
    assert_eq!(kit.collection.snapshot().parts().len(), 1);
    Ok(kit)
}

fn asked(
    kit: &Kit,
    query: &str,
    phrase_checks: u32,
    filter: Option<&str>,
) -> Result<Answer, Box<dyn std::error::Error>> {
    let filter = filter.map(str::to_owned);
    let request = Request { phrase_checks, filter, ..Request::one(query, 1_000_000) };
    Ok(search(&kit.pool, &kit.scopes(), &request, &Learned::default())?)
}

pub(crate) fn records(answer: &Answer) -> BTreeSet<usize> {
    let number = |at: &str| at.split_once("#r")?.1.split_once(':')?.0.parse().ok();
    answer.hits.iter().filter_map(|hit| number(&hit.at)).collect()
}

fn assert_records(kit: &Kit, query: &str, expected: &BTreeSet<usize>) -> Tested {
    for checks in CHECKS {
        let answer = asked(kit, query, checks, None)?;
        assert_eq!((&records(&answer), answer.partial.as_deref()), (expected, None), "{query}, {checks} checked first");
    }
    Ok(())
}

pub(crate) fn written(text: &str, phrase: &str) -> bool {
    let phrase = sequence(phrase);
    let spellings = std::iter::once(sequence(text)).chain(unbroken(text)).chain(level(text));
    spellings.into_iter().any(|words| holds(&words, &phrase))
}

fn drawn(random: &mut Seeded, words: &[&str], count: u64) -> Vec<String> {
    let choose = |_| words.get(far(random.below(u64::try_from(words.len()).unwrap_or(1)))).copied();
    (0..count).filter_map(choose).map(str::to_owned).collect()
}

struct Quoted {
    query: String,
    sides: Vec<Vec<String>>,
}

impl Quoted {
    fn drawn(random: &mut Seeded) -> Self {
        let mut phrase = || {
            let count = random.below(3).saturating_add(1);
            drawn(random, &PHRASE_WORDS, count).join(" ")
        };
        let (one, other, third) = (phrase(), phrase(), phrase());
        match random.below(3) {
            0 => Self { query: format!("\"{one}\""), sides: vec![vec![one]] },
            1 => Self { query: format!("\"{one}\" OR \"{other}\""), sides: vec![vec![one, other]] },
            _ => Self {
                query: format!("\"{third}\" \"{one}\" OR \"{other}\""),
                sides: vec![vec![third], vec![one, other]],
            },
        }
    }

    fn met_by(&self, parts: &[&str]) -> bool {
        let held = |phrase: &String| parts.iter().any(|part| written(part, phrase));
        self.sides.iter().all(|either| either.iter().any(held))
    }
}

fn assert_broken_and_glued_answered(asked_now: Range<usize>) -> Tested {
    let mut random = Seeded::new(78);
    let texts: Vec<String> = (0..190)
        .map(|number| {
            let count = random.below(9).saturating_add(1);
            format!("n{number} {}", drawn(&mut random, &BODY_WORDS, count).join(" "))
        })
        .collect();
    let kit = recorded(&texts)?;
    let modelled: Vec<(Quoted, BTreeSet<usize>)> = (0..60)
        .map(|_| {
            let quoted = Quoted::drawn(&mut random);
            let met = texts.iter().enumerate().filter(|(_, text)| quoted.met_by(&[text]));
            let expected = met.map(|(number, _)| number).collect();
            (quoted, expected)
        })
        .collect();
    let answered = modelled.iter().filter(|(_, expected)| !expected.is_empty()).count();
    assert!(answered > 15, "{answered} queries had an answer");
    for (quoted, expected) in modelled.get(asked_now).unwrap_or_default() {
        assert_records(&kit, &quoted.query, expected)?;
        let notes: BTreeSet<usize> = expected.iter().copied().filter(|number| number % 3 != 0).collect();
        for checks in [0, 4_096] {
            let filtered = asked(&kit, &quoted.query, checks, Some("kind = note"))?;
            assert_eq!(records(&filtered), notes, "{} of notes", quoted.query);
        }
    }
    Ok(())
}

#[test]
fn a_seeded_store_of_broken_and_glued_words_answers_the_first_thirty_quoted_texts_like_a_model_that_reads_every_passage()
-> Tested {
    assert_broken_and_glued_answered(0..30)
}

#[test]
fn a_seeded_store_of_broken_and_glued_words_answers_the_last_thirty_quoted_texts_like_a_model_that_reads_every_passage()
-> Tested {
    assert_broken_and_glued_answered(30..60)
}

#[test]
fn a_seeded_store_of_headed_documents_finds_quoted_texts_in_the_text_or_the_headings_over_it() -> Tested {
    let mut random = Seeded::new(79);
    let kit = Kit::new()?;
    let mut documents = Vec::new();
    for number in 0..45 {
        let heading = {
            let count = random.below(3).saturating_add(1);
            drawn(&mut random, &HEADING_WORDS, count).join(" ")
        };
        let count = random.below(6).saturating_add(1);
        let body = drawn(&mut random, &BODY_WORDS, count).join(" ");
        let filling = format!("The rooms of house{number} look to the garden. ").repeat(110);
        kit.tree.put(&format!("d{number:02}.md"), &format!("# {heading}\n\n{filling}\n\n{body}\n"));
        documents.push((heading, body));
    }
    one_segment_of(&kit, EVERY_ROW)?;
    let mut answered = 0;
    for _ in 0..40 {
        let quoted = Quoted::drawn(&mut random);
        let met = documents.iter().enumerate().filter(|(_, (heading, body))| quoted.met_by(&[heading, body]));
        let expected: BTreeSet<String> = met.map(|(number, _)| format!("kit/d{number:02}.md")).collect();
        answered += usize::from(!expected.is_empty());
        for checks in [0, 4_096] {
            let answer = asked(&kit, &quoted.query, checks, None)?;
            let found: BTreeSet<String> =
                answer.hits.iter().filter_map(|hit| Some(hit.at.rsplit_once(':')?.0.to_owned())).collect();
            assert_eq!(found, expected, "{}, {checks} checked first", quoted.query);
        }
    }
    assert!(answered > 10, "{answered} queries had an answer");
    Ok(())
}

#[test]
fn a_quoted_text_runs_over_two_headings_but_not_from_the_end_of_a_text_into_them() -> Tested {
    let kit = Kit::new()?;
    let filling = "The rooms are bright and look to the garden. ".repeat(120);
    kit.tree.put("flat.md", &format!("# Quiet\n\n## Harbour\n\n{filling}\n\nThe cellar is dry\n"));
    kit.sync()?;
    for checks in CHECKS {
        let over = asked(&kit, "\"quiet harbour\" \"cellar is dry\"", checks, None)?;
        assert_eq!(over.hits.len(), 1, "{checks}");
        for query in ["\"dry quiet\"", "\"dry quiet harbour\"", "\"harbour quiet\" \"cellar is dry\""] {
            assert_eq!(asked(&kit, query, checks, None)?.hits.len(), 0, "{query}, {checks}");
        }
    }
    Ok(())
}

#[test]
fn a_passage_of_one_word_with_lowered_digits_is_found_by_the_quoted_forms_of_it() -> Tested {
    let kit = recorded(&["H\u{2082}O\u{2082}".to_owned()])?;
    for query in ["\"h2 o2\"", "\"h2o2\"", "\"o2\"", "\"h2\""] {
        assert_records(&kit, query, &BTreeSet::from([0]))?;
    }
    assert_records(&kit, "\"o2 h2\"", &BTreeSet::new())?;
    assert_records(&kit, "\"h2 h2\"", &BTreeSet::new())
}

#[test]
fn a_repeated_word_is_quoted_as_often_as_the_text_holds_it_in_a_row() -> Tested {
    let kit = recorded(&["a a".to_owned(), "a a a".to_owned(), "a b a a".to_owned(), "a b a b a".to_owned()])?;
    assert_records(&kit, "\"a a\"", &BTreeSet::from([0, 1, 2]))?;
    assert_records(&kit, "\"a a a\"", &BTreeSet::from([1]))
}

#[test]
fn a_quoted_text_whose_word_no_passage_holds_leaves_the_other_side_of_or_answered() -> Tested {
    let mut texts: Vec<String> = (0..300).map(|number| format!("words plain n{number} h2 gale o2")).collect();
    texts.push("alpha beta".to_owned());
    texts.push("plain words here".to_owned());
    texts.push("H\u{2082}O\u{2082} water".to_owned());
    let kit = recorded(&texts)?;
    assert_records(&kit, "\"alpha beta\" OR \"gamma zebra\"", &BTreeSet::from([300]))?;
    assert_records(&kit, "\"gamma zebra\" OR \"alpha beta\"", &BTreeSet::from([300]))?;
    assert_records(&kit, "\"h2 o2\" OR \"plain words\"", &BTreeSet::from([301, 302]))
}

#[test]
fn two_pairs_of_quoted_texts_joined_by_or_answer_whichever_side_holds_the_earlier_passages() -> Tested {
    let texts = ["c d g h", "a b e f", "c d e f", "a b g h", "a b c d"].map(str::to_owned);
    let kit = recorded(&texts)?;
    let query = "\"a b\" OR \"c d\" \"e f\" OR \"g h\"";
    assert_records(&kit, query, &BTreeSet::from([0, 1, 2, 3]))
}

#[test]
fn a_quoted_word_that_most_passages_hold_only_inside_longer_words_finds_those_that_write_it() -> Tested {
    let mut texts: Vec<String> = (0..400).map(|number| format!("fooBar fooBar fooBar n{number}")).collect();
    let rest = " and a long rest of other words".repeat(8);
    texts.extend((0..3).map(|number| format!("bar n{number}{rest}")));
    let kit = recorded(&texts)?;
    assert_records(&kit, "\"bar\"", &BTreeSet::from([400, 401, 402]))
}

#[test]
fn passages_that_chain_by_places_but_fail_the_text_are_passed_until_those_that_hold_it() -> Tested {
    let failing = (0..450).map(|number| format!("foo-\nbar ba-\nz n{number}"));
    let rest = " and a long rest of other words".repeat(8);
    let holding = (0..10).map(|number| format!("foobar ba z n{number}{rest}"));
    let texts: Vec<String> = failing.chain(holding).collect();
    let kit = recorded(&texts)?;
    assert_records(&kit, "\"foobar ba z\"", &(450..460).collect())
}
