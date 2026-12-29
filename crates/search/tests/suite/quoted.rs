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
