use std::time::Duration;

use sift_core::time::Deadline;
use sift_index::words::Surveyed;
use sift_search::answer::{Learned, Refusal, Request};
use sift_search::search_counted;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(30);

fn surveyed(kit: &Kit, queries: &[&str], filter: Option<&str>) -> Result<Surveyed, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), EVERY);
    let request = Request {
        queries: queries.iter().map(|query| (*query).to_owned()).collect(),
        size: 100_000,
        filter: filter.map(str::to_owned),
        compact: false,
        fields: Vec::new(),
    };
    Ok(search_counted(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?.counts)
}

fn noted() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..3 {
        kit.tree.put(&format!("{number}.md"), &format!("---\ntype: note\n---\ngull number {number}"));
    }
    kit.sync()?;
    Ok(kit)
}

#[test]
fn a_filter_is_built_once_for_every_phrasing_of_a_search() -> Tested {
    let kit = noted()?;
    let one = surveyed(&kit, &["gull"], None)?;
    let two = surveyed(&kit, &["gull", "gull"], None)?;
    let filtered_one = surveyed(&kit, &["gull"], Some("type = note"))?;
    let filtered_two = surveyed(&kit, &["gull", "gull"], Some("type = note"))?;
    let without = (two.postings.saturating_sub(one.postings), two.bytes.saturating_sub(one.bytes));
    let filtered = (
        filtered_two.postings.saturating_sub(filtered_one.postings),
        filtered_two.bytes.saturating_sub(filtered_one.bytes),
    );
    assert_eq!(filtered, without);
    Ok(())
}
