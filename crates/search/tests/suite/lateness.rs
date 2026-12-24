use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Learned, Offer, Request, Scope};
use sift_search::search;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::meaning::{encode, meant};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const LATE: &str = "the deadline passed before the answer was whole";
const UNMEANT: &str = "meaning was left out, as the time ran out before the model answered";

fn scopes_of(collection: Arc<Collection>) -> Vec<Scope> {
    vec![Scope { name: NAME.to_owned(), collection }]
}

pub(crate) fn sweep(
    files: &Arc<Memory>,
    ticking: &Arc<Ticking>,
    request: &Request,
    learned: &Learned,
    budgets: std::ops::Range<u64>,
) -> Result<Vec<(u64, Answer)>, Box<dyn std::error::Error>> {
    let idle = Pool::start(0, Arc::new(Still::default()))?;
    ticking.tick(Duration::from_micros(1));
    let mut all = Vec::new();
    for budget in budgets {
        let cold = Arc::new(Collection::open(
            Arc::<Memory>::clone(files),
            Arc::<Ticking>::clone(ticking),
            &PathBuf::from("store"),
            Arc::new(Alone),
        )?);
        let deadline = Deadline::within(ticking.as_ref(), Duration::from_micros(budget));
        all.push((budget, search(&idle, &scopes_of(cold), request, deadline, learned)?));
    }
    idle.close()?;
    Ok(all)
}

pub(crate) fn quiet(kit: &Kit) -> Result<Arc<Memory>, Box<dyn std::error::Error>> {
    kit.pool.close()?;
    Ok(Arc::clone(&kit.files))
}

pub(crate) fn zebras() -> Result<(Arc<Ticking>, Kit), Box<dyn std::error::Error>> {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for number in 0..6 {
        kit.tree.put(&format!("{number}.md"), &format!("# Zebra {number}\n\nstripes of herd {number}"));
    }
    kit.sync()?;
    Ok((ticking, kit))
}

pub(crate) fn never_silent(all: &[(u64, Answer)], whole: &Answer) {
    for (budget, answer) in all {
        assert!(answer.partial.is_some() || answer.hits == whole.hits, "budget {budget}: {answer:?}");
        let told = answer.partial.as_deref().unwrap_or(LATE);
        assert!([LATE, UNMEANT, &format!("{UNMEANT}; {LATE}")].contains(&told), "budget {budget}: {told}");
    }
    assert_eq!(all.last().map(|(_, answer)| answer.partial.clone()), Some(None));
}

#[test]
fn a_word_search_out_of_time_while_scoring_says_so_even_with_no_hit_to_read() -> Tested {
    let (ticking, kit) = zebras()?;
    let whole = kit.search("zebra", 4000)?;
    assert_eq!(whole.hits.len(), 6);
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one("zebra", 4000), &Learned::default(), 0..300)?;
    never_silent(&all, &whole);
    Ok(())
}

#[test]
fn a_phrase_search_out_of_time_while_scoring_says_so_even_with_no_hit_to_read() -> Tested {
    let (ticking, kit) = zebras()?;
    let whole = kit.search("\"zebra\" stripes", 4000)?;
    assert_eq!(whole.hits.len(), 6);
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one("\"zebra\" stripes", 4000), &Learned::default(), 0..300)?;
    never_silent(&all, &whole);
    Ok(())
}

pub(crate) struct Boats {
    pub(crate) ticking: Arc<Ticking>,
    pub(crate) kit: Kit,
    pub(crate) encoder: Arc<dyn Encoder>,
}

pub(crate) fn boats() -> Result<Boats, Box<dyn std::error::Error>> {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for number in 0..6 {
        kit.tree.put(&format!("{number}.md"), &format!("# Ferry {number}\n\nstripes of herd {number}"));
    }
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, EVERY)?;
    Ok(Boats { ticking, kit, encoder })
}

#[test]
fn a_meaning_search_out_of_time_says_so_even_with_no_hit_to_read() -> Tested {
    let Boats { ticking, kit, encoder } = boats()?;
    let whole = meant(&kit, "boat", 4000, Some(&encoder))?;
    assert_eq!(whole.hits.len(), 6);
    let learned = Learned { meaning: Offer::Ready(Arc::clone(&encoder)), ranking: Offer::Off };
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one("boat", 4000), &learned, 0..400)?;
    never_silent(&all, &whole);
    Ok(())
}

fn once_whole_stays_whole(all: &[(u64, Answer)]) {
    for pair in all.windows(2) {
        let [(_, before), (budget, after)] = pair else { return };
        assert!(
            before.partial.is_some() || after.partial.is_none(),
            "a longer budget {budget} gave a late answer after a whole one: {after:?}"
        );
    }
}

#[test]
fn a_meaning_search_for_a_phrase_nobody_holds_out_of_time_says_so() -> Tested {
    let Boats { ticking, kit, encoder } = boats()?;
    let query = "boat \"herd stripes\"";
    let whole = meant(&kit, query, 4000, Some(&encoder))?;
    assert_eq!((whole.hits.len(), whole.partial.clone()), (0, None));
    let learned = Learned { meaning: Offer::Ready(Arc::clone(&encoder)), ranking: Offer::Off };
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one(query, 4000), &learned, 0..400)?;
    once_whole_stays_whole(&all);
    let least = first_whole(&all).ok_or("a whole answer")?;
    never_silent(&all, &whole);
    assert!(all.iter().take(5).all(|(_, answer)| answer.partial.as_deref().is_some_and(|told| told.ends_with(LATE))));
    assert_eq!(least, 88, "a search that reads the clock more or less often moves this budget");
    Ok(())
}

#[test]
fn a_deadline_passing_while_hits_are_assembled_leaves_the_rest_as_pointers_without_text() -> Tested {
    let (ticking, kit) = zebras()?;
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one("zebra", 4000), &Learned::default(), 0..40)?;
    let shapes: Vec<(u64, usize, usize, u64, Option<&str>)> = all
        .iter()
        .filter(|(budget, _)| [28, 33, 38].contains(budget))
        .map(|(budget, answer)| {
            (*budget, answer.hits.len(), answer.left_out.len(), answer.more, answer.partial.as_deref())
        })
        .collect();
    let pinned = [(28, 0, 3, 0, Some(LATE)), (33, 1, 2, 0, Some(LATE)), (38, 3, 3, 0, Some(LATE))];
    assert_eq!(shapes, pinned, "a search that reads the clock more or less often moves these budgets: {all:?}");
    Ok(())
}

fn first_whole(all: &[(u64, Answer)]) -> Option<u64> {
    all.iter().find(|(_, answer)| answer.partial.is_none()).map(|(budget, _)| *budget)
}

#[test]
fn a_hit_with_room_for_its_pointer_alone_is_read_as_cheaply_as_in_the_compact_form() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    kit.tree.put("0.md", "# Zebra\n\nstripes of herd");
    kit.sync()?;
    let pointer = kit.search("zebra", 4000)?.hits.first().map_or_default(|hit| hit.at.len());
    let request = Request::one("zebra", pointer);
    let compact = Request { compact: true, ..request.clone() };
    let files = quiet(&kit)?;
    let whole = sweep(&files, &ticking, &request, &Learned::default(), 0..400)?;
    let bare = sweep(&files, &ticking, &compact, &Learned::default(), 0..400)?;
    let left_out = |all: &[(u64, Answer)]| all.last().map(|(_, answer)| answer.left_out.len());
    assert_eq!((left_out(&whole), left_out(&bare)), (Some(1), Some(1)));
    assert_eq!(first_whole(&whole), first_whole(&bare));
    Ok(())
}
