use sift_search::answer::{Answer, Learned, Missing, Request};
use sift_search::refusal::Refusal;
use sift_search::search;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn missing(quoted: &str) -> Vec<Missing> {
    vec![Missing { word: quoted.to_owned(), nearest: None }]
}

fn among(kit: &Kit, query: &str, filter: &str) -> Result<Answer, Refusal> {
    let request = Request { filter: Some(filter.to_owned()), ..Request::one(query, 4_000) };
    search(&kit.pool, &kit.scopes(), &request, &Learned::default())
}

#[test]
fn a_phrase_that_only_the_filter_keeps_out_is_not_called_absent() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("memo.md", "---\nkind: memo\n---\nalpha beta");
    kit.tree.put("note.md", "---\nkind: note\n---\nbeta alpha");
    kit.sync()?;
    let held = among(&kit, "\"alpha beta\"", "kind = note")?;
    assert_eq!((held.hits.len(), held.absent, held.partial), (0, Vec::new(), None));
    let nowhere = among(&kit, "\"beta beta\"", "kind = note")?;
    assert_eq!((nowhere.hits.len(), nowhere.absent), (0, missing("\"beta beta\"")));
    Ok(())
}

#[test]
fn a_phrase_that_several_phrasings_quote_in_vain_is_called_absent_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "alpha beta gamma");
    kit.sync()?;
    let queries = vec!["\"beta alpha\" gamma".to_owned(), "\"beta alpha\"".to_owned(), "\"alpha beta\"".to_owned()];
    let request = Request { queries, ..Request::one("alpha", 4_000) };
    let answer = search(&kit.pool, &kit.scopes(), &request, &Learned::default())?;
    assert_eq!((answer.hits.len(), answer.absent), (1, missing("\"beta alpha\"")));
    Ok(())
}

fn found(kit: &Kit, query: &str) -> Result<Vec<String>, Refusal> {
    let mut found = kit.found(query)?;
    found.sort_unstable();
    Ok(found)
}

#[test]
fn or_between_two_quoted_texts_finds_the_passages_that_hold_either() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "the red fox sleeps");
    kit.tree.put("b.txt", "a blue heron wades");
    kit.tree.put("c.txt", "a red heron and a blue fox");
    kit.tree.put("d.txt", "the red fox and the blue heron");
    kit.sync()?;
    let (fox, heron, both) = ("kit/a.txt:1-1", "kit/b.txt:1-1", "kit/d.txt:1-1");
    assert_eq!(found(&kit, "\"red fox\" OR \"blue heron\"")?, [fox, heron, both]);
    assert_eq!(found(&kit, "\"red fox\" \"blue heron\"")?, [both]);
    assert_eq!(found(&kit, "\"red fox\" \"blue heron\" OR \"fox sleeps\"")?, [fox, both]);
    assert_eq!(found(&kit, "wades OR \"red fox\"")?, [fox, heron, both]);
    assert_eq!(found(&kit, "\"red fox\" OR \"blue heron\" -sleeps")?, [heron, both]);
    assert_eq!(found(&kit, "OR \"red fox\" OR")?, [fox, both]);
    Ok(())
}

#[test]
fn quoted_texts_joined_by_or_are_each_called_absent_only_where_no_passage_holds_them() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("memo.md", "---\nkind: memo\n---\nalpha beta gamma");
    kit.tree.put("note.md", "---\nkind: note\n---\ngamma beta alpha");
    kit.sync()?;
    let nowhere = kit.search("\"alpha gamma\" OR \"gamma alpha\"", 4_000)?;
    let named = [missing("\"alpha gamma\""), missing("\"gamma alpha\"")].concat();
    assert_eq!((nowhere.hits.len(), nowhere.absent), (0, named));
    let elsewhere = among(&kit, "\"alpha beta\" OR \"gamma alpha\"", "kind = note")?;
    assert_eq!((elsewhere.hits.len(), elsewhere.absent), (0, missing("\"gamma alpha\"")));
    Ok(())
}
