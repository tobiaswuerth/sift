use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Answer, Hit, Learned, MOST_QUERY, Refusal, Request, check};
use sift_search::search;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(kit: &Kit, queries: &[&str]) -> Result<Answer, Refusal> {
    let queries = queries.iter().map(|query| (*query).to_owned()).collect();
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(
        &kit.pool,
        &kit.scopes(),
        &Request { queries, size: 100_000, ..Request::one("", 0) },
        deadline,
        &Learned::default(),
    )
}

fn named(hits: &[Hit]) -> Vec<(&str, &[u32])> {
    hits.iter().map(|hit| (hit.at.as_str(), hit.phrasings.as_slice())).collect()
}

fn request(count: usize, length: usize, size: usize) -> Request {
    Request { queries: vec!["a".repeat(length); count], size, ..Request::one("", 0) }
}

fn refused(request: &Request) -> bool {
    matches!(check(request), Err(Refusal::Request(_)))
}

#[test]
fn each_phrasing_finds_its_own_document() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("z.txt", "zebra stripes");
    kit.tree.put("f.txt", "ferry boat");
    kit.tree.put("n.txt", "nothing relevant");
    kit.sync()?;
    let answer = asked(&kit, &["zebra", "ferry"])?;
    assert_eq!(named(&answer.hits), [("kit/z.txt:1-1", &[0][..]), ("kit/f.txt:1-1", &[1][..])]);
    Ok(())
}

#[test]
fn a_span_found_by_two_phrasings_appears_once_naming_both() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("z.txt", "zebra stripes");
    kit.tree.put("f.txt", "ferry boat");
    kit.sync()?;
    let answer = asked(&kit, &["zebra", "stripes", "ferry"])?;
    assert_eq!(named(&answer.hits), [("kit/z.txt:1-1", &[0, 1][..]), ("kit/f.txt:1-1", &[2][..])]);
    Ok(())
}

#[test]
fn two_spans_of_one_phrasing_inside_a_span_of_another_name_it_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("n.md", "# One\n\nalpha beta\n\n# Two\n\nalpha\n\n# Three\n\nalpha beta\n");
    kit.sync()?;
    let answer = asked(&kit, &["alpha", "beta"])?;
    assert_eq!(named(&answer.hits), [("kit/n.md:1-11", &[0, 1][..])]);
    Ok(())
}

#[test]
fn the_first_hits_alternate_between_phrasings() -> Tested {
    let kit = Kit::new()?;
    for number in 0..3 {
        kit.tree.put(&format!("z{number}.txt"), &format!("zebra z{number}"));
        kit.tree.put(&format!("f{number}.txt"), &format!("ferry f{number}"));
    }
    kit.sync()?;
    let answer = asked(&kit, &["zebra", "ferry"])?;
    let turns: Vec<&[u32]> = answer.hits.iter().map(|hit| hit.phrasings.as_slice()).collect();
    assert_eq!(turns, [&[0][..], &[1], &[0], &[1], &[0], &[1]]);
    Ok(())
}

#[test]
fn the_number_of_phrasings_is_limited_to_one_through_twenty() {
    assert!(!refused(&request(1, 1, 10)));
    assert!(!refused(&request(20, 1, 10)));
    assert!(refused(&request(21, 1, 10)));
    assert!(refused(&request(0, 1, 10)));
}

#[test]
fn a_phrasing_may_hold_sixteen_thousand_bytes() {
    assert!(!refused(&request(1, MOST_QUERY, 10)));
    assert!(refused(&request(1, MOST_QUERY + 1, 10)));
    let accented = |length: usize| Request { queries: vec!["\u{e4}".repeat(length)], ..Request::one("a", 10) };
    assert!(!refused(&accented(MOST_QUERY / 2)));
    assert!(refused(&accented(MOST_QUERY / 2 + 1)));
    let mixed = Request { queries: vec!["a".to_owned(), "b".repeat(MOST_QUERY + 1)], size: 10, ..Request::one("", 0) };
    assert!(refused(&mixed));
}

#[test]
fn an_answer_may_be_up_to_a_million_bytes() {
    assert!(!refused(&request(1, 1, 0)));
    assert!(!refused(&request(1, 1, 1_000_000)));
    assert!(refused(&request(1, 1, 1_000_001)));
}

#[test]
fn a_search_refuses_an_unchecked_request_before_looking() -> Tested {
    let kit = Kit::new()?;
    let many = ["zebra"; 21];
    assert!(matches!(asked(&kit, &many).err(), Some(Refusal::Request(_))));
    assert!(matches!(asked(&kit, &[]).err(), Some(Refusal::Request(_))));
    Ok(())
}

#[test]
fn a_phrasing_with_fewer_hits_gives_up_its_turns_to_the_others() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("f.txt", "ferry boat");
    for number in 0..3 {
        kit.tree.put(&format!("z{number}.txt"), &format!("zebra z{number}"));
    }
    kit.sync()?;
    let answer = asked(&kit, &["zebra", "ferry"])?;
    let turns: Vec<&[u32]> = answer.hits.iter().map(|hit| hit.phrasings.as_slice()).collect();
    assert_eq!(turns, [&[0][..], &[1], &[0], &[0]]);
    Ok(())
}

#[test]
fn a_refused_request_says_what_to_change() {
    let refusal = check(&request(21, 1, 10)).err().map(|refusal| refusal.to_string());
    assert_eq!(refusal.as_deref(), Some("give between 1 and 20 phrasings, not 21"));
    let long = check(&request(1, MOST_QUERY + 1, 10)).err().map(|error| error.to_string());
    assert_eq!(long.as_deref(), Some("a phrasing holds 16001 bytes: keep each to 16000"));
}
