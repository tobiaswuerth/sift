use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Answer, LACKING, Learned, Refusal, Request, Scope};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn scope(name: &str, kit: &Kit) -> Scope {
    Scope { name: name.to_owned(), collection: Arc::clone(&kit.collection) }
}

fn both(alpha: &Kit, beta: &Kit) -> Vec<Scope> {
    vec![scope("alpha", alpha), scope("beta", beta)]
}

fn asked(kit: &Kit, scopes: &[Scope], query: &str) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(&kit.pool, scopes, &Request::one(query, 100_000), deadline, &Learned::default())
}

fn places(answer: &Answer) -> Vec<&str> {
    answer.hits.iter().map(|hit| hit.at.as_str()).collect()
}

fn passages(
    kit: &Kit,
    prefix: &str,
    held: &str,
    with: usize,
    without: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    for number in 0..with {
        kit.tree.put(&format!("{prefix}{number}.txt"), &format!("{held} {prefix}w{number}"));
    }
    for number in 0..without {
        kit.tree.put(&format!("{prefix}x{number}.txt"), &format!("filler {prefix}v{number}"));
    }
    kit.sync()?;
    Ok(())
}

#[test]
fn a_hit_of_each_collection_is_named_by_its_collection() -> Tested {
    let (alpha, beta) = (Kit::new()?, Kit::new()?);
    alpha.tree.put("notes/a.txt", "the gull cries");
    beta.tree.put("notes/b.txt", "a gull in flight");
    beta.tree.put("copy.txt", "a gull in flight");
    alpha.sync()?;
    beta.sync()?;
    let answer = asked(&alpha, &both(&alpha, &beta), "gull")?;
    let mut found = places(&answer);
    found.sort_unstable();
    assert_eq!(found, ["alpha/notes/a.txt:1-1", "beta/copy.txt:1-1"]);
    let twin = answer.hits.iter().find(|hit| hit.at.starts_with("beta/")).ok_or("the beta hit")?;
    assert_eq!(twin.copies.len(), 1);
    assert!(twin.copies.iter().all(|copy| copy.starts_with("beta/")), "{:?}", twin.copies);
    Ok(())
}

#[test]
fn a_word_rare_in_one_collection_is_weighed_by_its_frequency_in_both() -> Tested {
    let (alpha, beta) = (Kit::new()?, Kit::new()?);
    passages(&alpha, "a", "gull", 9, 1)?;
    passages(&beta, "b", "gull", 1, 9)?;
    let answer = asked(&alpha, &both(&alpha, &beta), "gull")?;
    let found = places(&answer);
    assert_eq!(found.len(), 10);
    let last = found.last().copied();
    assert_eq!(last, Some("beta/b0.txt:1-1"), "pooled over 20 passages the word weighs the same in both: {found:?}");
    assert!(found.iter().take(9).all(|at| at.starts_with("alpha/")), "{found:?}");
    Ok(())
}

#[test]
fn a_word_frequent_in_one_collection_ranks_below_a_word_rare_in_both() -> Tested {
    let (alpha, beta) = (Kit::new()?, Kit::new()?);
    passages(&alpha, "a", "tide", 8, 2)?;
    alpha.tree.put("anchor.txt", "anchor solo");
    alpha.sync()?;
    passages(&beta, "b", "net", 1, 9)?;
    beta.tree.put("anchor2.txt", "anchor duo");
    beta.sync()?;
    let answer = asked(&alpha, &both(&alpha, &beta), "tide anchor")?;
    let found = places(&answer);
    let anchors = ["alpha/anchor.txt:1-1", "beta/anchor2.txt:1-1"];
    let first_two: Vec<&str> = found.iter().take(2).copied().collect();
    assert!(first_two.iter().all(|at| anchors.contains(at)), "{found:?}");
    assert_eq!(found.len(), 10, "{found:?}");
    Ok(())
}

#[test]
fn a_collection_whose_files_fail_is_left_out_with_a_note_while_the_other_answers() -> Tested {
    let (alpha, beta) = (Kit::new()?, Kit::new()?);
    alpha.tree.put("a.txt", "the gull cries");
    beta.tree.put("b.txt", "a gull in flight");
    alpha.sync()?;
    beta.sync()?;
    let scopes = both(&alpha, &beta);
    let lexicons: Vec<_> = beta
        .files
        .faults
        .paths()
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "lex"))
        .collect();
    let [lexicon] = lexicons.as_slice() else { return Err("one lexicon file".into()) };
    sift_store::files::Files::remove(beta.files.as_ref(), lexicon)?;
    let answer = asked(&alpha, &scopes, "gull")?;
    assert_eq!(places(&answer), ["alpha/a.txt:1-1"]);
    assert_eq!(answer.partial, Some(format!("beta {LACKING}: {}", lexicon.display())));
    Ok(())
}

#[test]
fn a_pointer_whose_lines_are_not_numbers_is_refused_as_malformed() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("same.txt", "from kit");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let excerpt = Excerpt { shape: &View::Lines, size: 100, fields: &[] };
    let refused = read(&kit.scopes(), "kit/same.txt:one-two", excerpt, deadline).err();
    assert_eq!(refused, Some(Refusal::Pointer("kit/same.txt:one-two".to_owned())));
    let empty = read(&kit.scopes(), "kit/same.txt:", excerpt, deadline).err();
    assert_eq!(empty, Some(Refusal::Pointer("kit/same.txt:".to_owned())));
    Ok(())
}

#[test]
fn reading_names_the_collection_and_refuses_what_it_cannot_place() -> Tested {
    let (alpha, beta) = (Kit::new()?, Kit::new()?);
    alpha.tree.put("same.txt", "from alpha");
    beta.tree.put("same.txt", "from beta");
    alpha.sync()?;
    beta.sync()?;
    let scopes = both(&alpha, &beta);
    let deadline = || Deadline::within(alpha.clock.as_ref(), Duration::from_secs(30));
    assert_eq!(
        read(&scopes, "beta/same.txt:1-1", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, deadline())?.text,
        "from beta"
    );
    assert_eq!(
        read(&scopes, "alpha/same.txt", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, deadline())?.text,
        "from alpha"
    );
    let unknown =
        read(&scopes, "gamma/same.txt:1-1", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, deadline()).err();
    assert_eq!(unknown, Some(Refusal::Unknown("gamma/same.txt".to_owned())));
    let lacking =
        read(&scopes, "same.txt:1-1", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, deadline()).err();
    assert_eq!(lacking, Some(Refusal::Pointer("same.txt:1-1".to_owned())));
    let nameless =
        read(&scopes, "/same.txt:1-1", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, deadline()).err();
    assert_eq!(nameless, Some(Refusal::Pointer("/same.txt:1-1".to_owned())));
    Ok(())
}

#[test]
fn searching_no_collection_is_refused() -> Tested {
    let kit = Kit::new()?;
    let refused = asked(&kit, &[], "gull").err();
    assert!(matches!(refused, Some(Refusal::Request(_))), "{refused:?}");
    Ok(())
}
