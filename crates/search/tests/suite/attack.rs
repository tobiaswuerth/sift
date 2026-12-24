use std::sync::Arc;
use std::time::Duration;

use sift_core::filter::Unfiltered;
use sift_core::passages::Policy;
use sift_core::query::Refused;
use sift_core::time::Deadline;
use sift_search::answer::{LACKING, Learned, MOST_SIZE, Refusal, Request, check};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_store::files::Files;
use sift_sync::{Plan, sync};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

const BROKEN_OFF: &str = "kit was searched in part, as a step of the search broke off by a fault of sift: search again, and report it if it stays";

type Tested = Result<(), Box<dyn std::error::Error>>;

fn deadline(kit: &Kit) -> Deadline {
    Deadline::within(kit.clock.as_ref(), Duration::from_secs(30))
}

fn asked(kit: &Kit, request: &Request, when: Deadline) -> Result<sift_search::answer::Answer, Refusal> {
    search(&kit.pool, &kit.scopes(), request, when, &Learned::default())
}

#[test]
fn overlapping_spans_of_one_document_are_one_hit_naming_both_phrasings() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("n.md", "# One\n\nedge common\n\n# Two\n\ncommon only\n\n# Three\n\nedge common");
    kit.tree.put("e.txt", "common common common");
    kit.sync()?;
    let queries = vec!["edge".to_owned(), "common".to_owned()];
    let answer = asked(&kit, &Request { queries, ..Request::one("edge", 100_000) }, deadline(&kit))?;
    let named: Vec<(&str, &[u32])> =
        answer.hits.iter().map(|hit| (hit.at.as_str(), hit.phrasings.as_slice())).collect();
    assert_eq!(named, [("kit/n.md:1-11", &[0, 1][..]), ("kit/e.txt:1-1", &[1][..])]);
    assert_eq!(answer.partial, None);
    Ok(())
}

#[test]
fn a_quoted_phrase_is_not_named_absent_when_the_words_leg_breaks() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "alpha beta gamma");
    kit.sync()?;
    kit.files.faults.unwind_on_read(".lex", 1);
    let answer = asked(&kit, &Request::one("\"alpha beta\"", 100_000), deadline(&kit))?;
    assert_eq!(answer.hits, []);
    assert_eq!(answer.absent, []);
    assert_eq!(answer.partial.as_deref(), Some(BROKEN_OFF));
    Ok(())
}

#[test]
fn a_search_whose_filter_cannot_be_read_in_time_answers_late_and_says_so() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\nyear: 2024\n---\n# Zebra\n\nstripes of herd");
    kit.sync()?;
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let filter = Some("year >= 2000".to_owned());
    let answer = asked(&kit, &Request { filter, ..Request::one("zebra", 1000) }, passed)?;
    assert_eq!(answer.hits, []);
    assert_eq!(answer.partial.as_deref(), Some("the deadline passed before the answer was whole"));
    Ok(())
}

#[test]
fn a_read_from_a_collection_whose_catalog_is_lost_names_the_lack() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "zebra stripes");
    kit.sync()?;
    let catalog = kit
        .files
        .faults
        .paths()
        .into_iter()
        .find(|path| path.to_string_lossy().contains("catalog"))
        .ok_or("a catalog file")?;
    let gone = Arc::new(kit.files.faults.restarted());
    Files::remove(gone.as_ref(), &catalog)?;
    let hurt = kit.again(&gone)?;
    let told = format!("kit {LACKING}");
    assert_eq!(hurt.search("zebra", 1000)?.partial, Some(told));
    let lacked = Refusal::Lacking { pointer: "kit/a.md".to_owned(), reason: LACKING.to_owned() };
    assert_eq!(hurt.read("kit/a.md", 100).err(), Some(lacked));
    Ok(())
}

#[test]
fn only_stop_marks_and_unbalanced_quotes_are_refused_by_the_query() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "zebra stripes");
    kit.sync()?;
    for query in ["...", "---", "\"\""] {
        let refused = asked(&kit, &Request::one(query, 1000), deadline(&kit)).err();
        assert_eq!(refused, Some(Refusal::Query(Refused::Empty)), "{query:?}");
    }
    for query in ["\"zebra", "zebra\""] {
        let refused = asked(&kit, &Request::one(query, 1000), deadline(&kit)).err();
        assert_eq!(refused, Some(Refusal::Query(Refused::Unclosed)), "{query:?}");
    }
    Ok(())
}

#[test]
fn a_filter_a_thousand_levels_deep_is_refused_before_any_read() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "zebra stripes");
    kit.sync()?;
    let deep = format!("{}id = \"x\"{}", "(".repeat(996), ")".repeat(996));
    let nested = Request { filter: Some(deep), ..Request::one("zebra", 1000) };
    let nested_err = asked(&kit, &nested, deadline(&kit)).err();
    assert_eq!(nested_err, Some(Refusal::Filter(Unfiltered("it nests more than 16 levels deep".to_owned()))));
    let huge = format!("{}id = \"x\"{}", "(".repeat(1000), ")".repeat(1000));
    let long = Request { filter: Some(huge), ..Request::one("zebra", 1000) };
    let long_err = asked(&kit, &long, deadline(&kit)).err();
    assert_eq!(long_err, Some(Refusal::Request("the filter holds more than 2000 bytes".to_owned())));
    Ok(())
}

#[test]
fn a_size_of_two_to_the_sixty_third_is_refused() {
    let huge = 1_usize << 63;
    assert_eq!(
        check(&Request::one("a", huge)),
        Err(Refusal::Request(format!("size {huge} is past the largest answer, {MOST_SIZE} bytes")))
    );
}

#[test]
fn a_pointer_with_reversed_or_past_end_lines_is_refused_or_clamped() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "one\ntwo\nthree");
    kit.sync()?;
    let excerpt = Excerpt { shape: &View::Lines, size: 100, fields: &[] };
    let reversed = read(&kit.scopes(), "kit/a.txt:3-2", excerpt, deadline(&kit)).err();
    assert_eq!(reversed, Some(Refusal::Pointer("kit/a.txt:3-2".to_owned())));
    let past = read(&kit.scopes(), "kit/a.txt:99-100", excerpt, deadline(&kit)).err();
    assert_eq!(
        past.map(|refusal| refusal.to_string()).as_deref(),
        Some("`kit/a.txt:99-100` asks for lines past the document's last line, 3: ask for lines up to 3")
    );
    let clamped = read(&kit.scopes(), "kit/a.txt:1-999", excerpt, deadline(&kit))?;
    assert_eq!((clamped.at.as_str(), clamped.text.as_str(), clamped.rest), ("kit/a.txt:1-3", "one\ntwo\nthree", None));
    Ok(())
}

#[test]
fn twenty_phrasings_of_ten_thousand_characters_are_answered_in_one_call() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "zebra stripes");
    kit.sync()?;
    let long = "zebra ".repeat(1666);
    let queries = vec![long; 20];
    let request = Request { queries, ..Request::one("zebra", 1000) };
    let answer = asked(&kit, &request, deadline(&kit))?;
    assert_eq!(answer.hits.len(), 1);
    assert_eq!(answer.partial, None);
    assert_eq!(answer.absent, []);
    Ok(())
}

fn capped_store() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..301 {
        kit.tree.put(&format!("f{number}.md"), &format!("alpha beta number{number}"));
    }
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: 302,
        segment_bytes: u64::MAX,
        every: Duration::from_secs(600),
        rooms: [2, 1, 1, 1, 1, 1],
        source: "tree".to_owned(),
        converter: None,
        encoder: None,
        dimensions: None,
    };
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan)?;
    Ok(kit)
}

#[test]
fn a_phrase_search_over_a_capped_segment_names_the_cap_once_for_every_phrasing() -> Tested {
    let kit = capped_store()?;
    let queries = vec!["\"alpha beta\"".to_owned(); 2];
    let request = Request { queries, phrase_checks: 300, ..Request::one("zebra", 1_000_000) };
    let answer = asked(&kit, &request, deadline(&kit))?;
    let capped = "more than 300 passages of a segment hold the words of a quoted phrase: only the 300 best \
                  by those words were checked for it";
    assert_eq!(answer.partial.as_deref(), Some(capped));
    Ok(())
}
