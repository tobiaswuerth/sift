use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Learned, Missing, Refusal, Request, Scope};
use sift_search::search;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn missing(quoted: &str) -> Vec<Missing> {
    vec![Missing { word: quoted.to_owned(), nearest: None }]
}

fn among(kit: &Kit, query: &str, filter: &str) -> Result<Answer, Refusal> {
    let request = Request { filter: Some(filter.to_owned()), ..Request::one(query, 4_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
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
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request { queries, ..Request::one("alpha", 4_000) };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    assert_eq!((answer.hits.len(), answer.absent), (1, missing("\"beta alpha\"")));
    Ok(())
}

#[test]
fn a_phrase_is_checked_in_as_many_passages_as_the_time_allows_though_nothing_is_left_to_read() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for number in 0..40 {
        kit.tree.put(&format!("{number}.txt"), &format!("zebra stripes {number}"));
    }
    kit.sync()?;
    kit.pool.close()?;
    let idle = Pool::start(0, Arc::new(Still::default()))?;
    let collection = Arc::new(Collection::open(
        Arc::<Memory>::clone(&kit.files),
        Arc::<Ticking>::clone(&ticking),
        &PathBuf::from("store"),
        Arc::new(Alone),
    )?);
    let scopes = vec![Scope { name: NAME.to_owned(), collection }];
    let request = Request { compact: true, ..Request::one("\"zebra stripes\"", 100_000) };
    let within = |budget: u64| {
        let deadline = Deadline::within(ticking.as_ref(), Duration::from_micros(budget));
        search(&idle, &scopes, &request, deadline, &Learned::default())
    };
    assert_eq!(within(10_000_000)?.hits.len(), 40);
    ticking.tick(Duration::from_micros(1));
    let mut held = BTreeSet::new();
    for budget in 0..200 {
        let answer = within(budget)?;
        held.insert(answer.hits.len().saturating_add(answer.left_out.len()));
    }
    idle.close()?;
    assert!(held.range(1..40).count() > 30, "{held:?}");
    Ok(())
}
