use std::ops::Range;

use sift_search::answer::{Answer, Learned, Request};
use sift_search::refusal::Refusal;
use sift_search::search;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn said(numbers: Range<usize>, word: impl Fn(usize) -> String) -> String {
    numbers.map(word).collect::<Vec<_>>().join(" ")
}

fn zebras(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..count {
        kit.tree.put(&format!("{number:03}.md"), &format!("zebra word{number} stripes{number}"));
    }
    kit.sync()?;
    Ok(kit)
}

fn asked(kit: &Kit, query: String) -> Result<Answer, Refusal> {
    let request = Request { queries: vec![query], compact: true, ..Request::one("", 1_000_000) };
    search(&kit.pool, &kit.scopes(), &request, &Learned::default())
}

#[test]
fn a_quoted_text_of_more_than_64_words_is_asked_for_by_its_first_64_and_the_answer_says_so() -> Tested {
    let kit = zebras(70)?;
    let quoted = format!("\"{}\"", said(0..70, |number| format!("stripes{number}")));
    let told = asked(&kit, quoted)?.partial.unwrap_or_default();
    let cut = "a phrasing quotes more than 64 words: only its first 64 quoted words were asked for as phrases";
    assert!(told.contains(cut), "{told}");
    let many_words = format!("wor* {}", said(0..60, |number| format!("stripes{number}")));
    let unquoted = asked(&kit, many_words)?.partial.unwrap_or_default();
    assert!(unquoted.contains("was searched by words for its first 64") && !unquoted.contains(cut), "{unquoted}");
    Ok(())
}
