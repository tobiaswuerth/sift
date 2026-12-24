use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Learned, Request};
use sift_search::search;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn sentences(numbers: Range<usize>) -> String {
    let said: Vec<String> = numbers.map(|number| format!("Sentence n{number} says caf\u{e9}. ")).collect();
    said.concat()
}

#[test]
fn the_text_of_a_hit_that_does_not_fit_begins_with_the_passage_that_matched() -> Tested {
    let kit = Kit::new()?;
    let line = format!("{}The needle lies here. {}", sentences(0..6_000), sentences(6_000..6_020));
    let line = line.trim_end();
    kit.tree.put("long.txt", line);
    kit.sync()?;
    let whole = kit.search("needle", 1_000_000)?;
    let uncut: Vec<(&str, bool)> = whole.hits.iter().map(|hit| (hit.text.as_str(), hit.cut)).collect();
    assert_eq!(uncut, [(line, false)]);
    let cut = kit.search("needle", 5_000)?;
    let hit = cut.hits.first().ok_or("a cut hit")?;
    assert_eq!((hit.at.as_str(), hit.cut), ("kit/long.txt:1-1", true));
    assert!(hit.text.contains("The needle lies here."), "{}", hit.text);
    assert!(line.contains(&hit.text), "{}", hit.text);
    assert!(cut.cost() <= 5_000);
    let tight = kit.search("needle", 200)?;
    let short = tight.hits.first().ok_or("a short hit")?;
    assert!(short.text.contains("The needle lies here."), "{}", short.text);
    assert!(short.cut && line.contains(&short.text) && tight.cost() <= 200, "{}", short.text);
    Ok(())
}

#[test]
fn a_hit_of_several_passages_is_cut_from_the_best_of_them() -> Tested {
    let kit = Kit::new()?;
    let filler = |name: &str| (0..180).map(|number| format!("{name}{number}")).collect::<Vec<_>>().join(" ");
    let sections = [("first", "needle"), ("second", "needle needle needle needle needle needle"), ("third", "needle")];
    let text: Vec<String> =
        sections.iter().map(|(name, words)| format!("# {name}\n\n{words} {}\n\n", filler(name))).collect();
    kit.tree.put("long.md", &text.concat());
    kit.sync()?;
    let whole = kit.search("needle", 1_000_000)?;
    assert_eq!((whole.hits.len(), whole.hits.first().map(|hit| hit.cut)), (1, Some(false)));
    let cut = kit.search("needle", 1_000)?;
    let hit = cut.hits.first().ok_or("a hit")?;
    assert!(hit.cut && hit.text.starts_with("# second\n\nneedle needle"), "{}", hit.text);
    Ok(())
}

fn filler(words: usize) -> String {
    let said: Vec<String> = (0..words).map(|number| format!("filler{number} ")).collect();
    said.concat()
}

#[test]
fn a_hit_just_over_the_size_keeps_what_lies_before_its_best_passage() -> Tested {
    let kit = Kit::new()?;
    let text = format!("# first\n\n{} needle {}\n\n# last\n\nneedle needle needle", "\u{e9}".repeat(40), filler(200));
    kit.tree.put("long.md", &text);
    kit.sync()?;
    let whole = kit.search("needle", 1_000_000)?;
    assert_eq!(whole.hits.len(), 1);
    for less in 5..15 {
        let size = whole.cost().saturating_sub(less);
        let cut = kit.search("needle", size)?;
        let hit = cut.hits.first().ok_or("a hit")?;
        assert!(hit.cut && text.ends_with(&hit.text), "{}", hit.text);
        assert!((size.saturating_sub(4)..=size).contains(&cut.cost()), "{} of {size}", cut.cost());
    }
    Ok(())
}

#[test]
fn a_long_passage_of_one_line_is_cut_around_the_words_that_matched() -> Tested {
    let kit = Kit::new()?;
    let line = format!("common {}common needle {}", filler(250), filler(60));
    kit.tree.put("line.txt", line.trim_end());
    kit.sync()?;
    for query in ["needle", "common needle", "nee*", "\"common needle\""] {
        let cut = kit.search(query, 800)?;
        let hit = cut.hits.first().ok_or("a hit")?;
        assert!(hit.cut && hit.text.contains("filler249 common needle filler0"), "{query}: {}", hit.text);
        assert!(line.contains(&hit.text) && cut.cost() <= 800, "{query}");
    }
    let early = kit.search("filler30", 800)?;
    assert!(early.hits.first().is_some_and(|hit| hit.cut && hit.text.starts_with("common filler0")), "{early:?}");
    Ok(())
}

#[test]
fn half_of_what_fits_stands_before_the_word_that_matched_from_a_whole_word_on() -> Tested {
    let kit = Kit::new()?;
    let hundreds = |from: usize| (from..from + 100).map(|number| format!("word{number} ")).collect::<Vec<_>>().concat();
    let line = format!("{}needle {}", hundreds(100), hundreds(200));
    kit.tree.put("line.txt", line.trim_end());
    kit.sync()?;
    for size in 500..520 {
        let cut = kit.search("needle", size)?;
        let hit = cut.hits.first().ok_or("a hit")?;
        let (before, half) = (hit.text.find("needle").ok_or("the word")?, hit.text.len() / 2);
        assert!(before <= half && half < before + "word100 ".len(), "{size}: {before} of {half}");
        assert!(hit.text.starts_with("word1"), "{}", hit.text);
    }
    Ok(())
}

#[test]
fn a_hit_is_cut_within_its_best_passage_though_a_later_one_holds_more_of_the_words() -> Tested {
    let kit = Kit::new()?;
    let best = format!("# first\n\nneedle needle needle needle needle {}", filler(180));
    kit.tree.put("long.md", &format!("{best}\n\n# last\n\nneedle thimble {}", filler(180)));
    kit.sync()?;
    let queries = vec!["needle".to_owned(), "thimble".to_owned()];
    let request = Request { queries, ..Request::one("", 1_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let cut = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    let hit = cut.hits.first().ok_or("a hit")?;
    assert_eq!((hit.cut, hit.phrasings.as_slice()), (true, &[0, 1][..]));
    assert!(hit.text.starts_with("# first\n\nneedle needle"), "{}", hit.text);
    Ok(())
}

#[test]
fn a_hit_that_only_meaning_found_is_cut_from_the_beginning_of_its_passage() -> Tested {
    let kit = Kit::new()?;
    let line = format!("ferry {}ferry", filler(250));
    kit.tree.put("line.txt", &line);
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, Duration::from_secs(60))?;
    let found = meant(&kit, "boat", 800, Some(&encoder))?;
    assert!(found.hits.first().is_some_and(|hit| hit.cut && hit.text.starts_with("ferry filler0")), "{found:?}");
    Ok(())
}
