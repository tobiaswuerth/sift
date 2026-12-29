use sift_search::answer::{Answer, Learned, Request};
use sift_search::search;
use sift_testkit::kit::Kit;

use crate::buried::one_segment_of;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(kit: &Kit, queries: Vec<String>) -> Result<Answer, Box<dyn std::error::Error>> {
    let request = Request { queries, ..Request::one("", 1_000_000) };
    Ok(search(&kit.pool, &kit.scopes(), &request, &Learned::default())?)
}

fn texts(answer: &Answer) -> Vec<&str> {
    let mut found: Vec<&str> = answer.hits.iter().map(|hit| hit.text.as_str()).collect();
    found.sort_unstable();
    found
}

#[test]
fn a_word_written_together_finds_its_parts_where_no_text_writes_it_so() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "an XML parser");
    kit.tree.put("b.md", "the GPT 4 model");
    kit.tree.put("c.md", "nothing of the kind");
    kit.sync()?;
    for (query, whole, text) in
        [("XMLParser", "xmlparser", "an XML parser"), ("gpt4", "gpt4", "the GPT 4 model"), ("qqzz", "qqzz", "")]
    {
        let answer = kit.search(query, 4_000)?;
        assert_eq!(texts(&answer), text.lines().collect::<Vec<_>>(), "{query}");
        assert_eq!(answer.absent.iter().map(|missing| missing.word.as_str()).collect::<Vec<_>>(), [whole]);
    }
    Ok(())
}

fn letter(number: usize) -> char {
    ('a'..='z').nth(number).unwrap_or_default()
}

fn word(beginning: usize, ending: usize) -> String {
    format!("{}q{}{}", letter(beginning), letter(ending / 26), letter(ending % 26))
}

fn worded(beginnings: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for beginning in 0..beginnings {
        for ending in 0..70 {
            kit.tree.put(&format!("{beginning:02}/{ending:02}.txt"), &word(beginning, ending));
        }
    }
    one_segment_of(&kit, 10_000)?;
    Ok(kit)
}

const BOUNDED: &str = "the words that begin as asked are too many for one question: its 1280 most common were searched";

#[test]
fn the_words_given_by_their_beginning_are_bounded_for_the_whole_question_the_most_common_first() -> Tested {
    let kit = worded(21)?;
    kit.tree.put("often.txt", &format!("{0}\n\n{0} here", word(20, 5)));
    kit.sync()?;
    let beginnings =
        |count: usize| (0..count).map(|number| format!("{}q*", letter(number))).collect::<Vec<_>>().join(" ");
    let fits = asked(&kit, vec![beginnings(20)])?;
    let told = fits.partial.ok_or("the notes of each beginning")?;
    assert!(!told.contains(BOUNDED), "{told}");
    let past = asked(&kit, vec![beginnings(21)])?;
    let bounded = past.partial.ok_or("the note of the bound")?;
    assert_eq!(bounded.matches(BOUNDED).count(), 1, "{bounded}");
    let shared = asked(
        &kit,
        (0..21)
            .step_by(3)
            .map(|from| (from..from + 3).map(|number| format!("{}q*", letter(number))).collect::<Vec<_>>().join(" "))
            .collect(),
    )?;
    assert!(shared.partial.is_some_and(|note| note.contains(BOUNDED)));
    let last = format!("{}q*", letter(20));
    let crowded = asked(&kit, vec![beginnings(20), last])?;
    let found = |answer: &Answer, text: &str| answer.hits.iter().any(|hit| hit.text == text);
    assert!(found(&crowded, &word(20, 5)), "the most common word is searched though its beginning comes last");
    Ok(())
}

#[test]
fn a_note_is_given_once_for_a_question_however_many_phrasings_it_holds() -> Tested {
    let kit = worded(1)?;
    let answer = asked(&kit, vec!["aq*".to_owned(), "aq* aqaa".to_owned(), "aqab aq*".to_owned()])?;
    let note = "`aq*` matched 70 words: the 64 most common were searched";
    assert_eq!(answer.partial.as_deref(), Some(note));
    Ok(())
}

#[test]
fn a_word_that_several_phrasings_begin_counts_once_for_the_question() -> Tested {
    let kit = worded(2)?;
    let answer = asked(&kit, vec!["aq* bq*".to_owned(); 20])?;
    let told = answer.partial.unwrap_or_default();
    assert!(told.contains("`aq*` matched 70 words") && !told.contains("too many"), "{told}");
    assert_eq!(answer.hits.len(), 128);
    Ok(())
}

#[test]
fn a_word_that_is_asked_for_and_also_begins_as_asked_weighs_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("one.txt", "aqaa");
    kit.tree.put("two.txt", "aqab aqab");
    kit.sync()?;
    assert_eq!(kit.found("aqaa aq*")?, ["kit/two.txt:1-1", "kit/one.txt:1-1"]);
    Ok(())
}

#[test]
fn twenty_phrasings_of_different_beginnings_are_searched_for_1280_words_together() -> Tested {
    let kit = worded(26)?;
    let begun = |number: usize| format!("{}q*", letter(number));
    let queries = (0..20).map(|number| match number {
        0..6 => format!("{} {}", begun(number), begun(number + 20)),
        _ => begun(number),
    });
    let answer = asked(&kit, queries.collect())?;
    assert_eq!(answer.hits.len(), 1_280);
    assert_eq!(answer.partial.map(|told| told.matches(BOUNDED).count()), Some(1));
    Ok(())
}
