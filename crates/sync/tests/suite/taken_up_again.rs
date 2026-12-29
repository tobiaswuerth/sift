use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;
use std::time::Duration;

use sift_convert::ConvertFault;
use sift_core::held::locked;
use sift_core::time::Clock;
use sift_sched::pool::Pool;
use sift_testkit::clock::{Still, until};
use sift_testkit::drawer::{DrawLot, reopen};
use sift_testkit::memory::stalled_write;

use crate::drawn_otherwise::hold_drawn;
use crate::held_twins::{BYTES, twin, twins};
use crate::nested::Tested;
use crate::reading_rig::{ReadingRig, all, asked, back, ended, held, texts, texts_of};
use crate::staged::Staged;

const PLACES: usize = 3;
const THREADS: usize = 4;
const GIVEN: u64 = 1 + 2 + 8 + 2;
const SCAN: &str = "a.aa";
const TWIN: &str = "deep/b.aa";
const OTHER: &str = "z.aa";

fn held_undrawn(clock: &Arc<Still>, twins: &[&str], pages: u32) -> Tested<ReadingRig> {
    let still: Arc<dyn Clock> = Arc::<Still>::clone(clock);
    let mut rig = ReadingRig { side_by_side: 2, ..ReadingRig::timed(PLACES, still)? };
    rig.readable("all.aa", pages)?;
    for name in twins {
        twin(&rig, name, pages);
    }
    rig.scanned(OTHER, 1)?;
    rig.holding(OTHER, &[1])?;
    rig.drawer.close(ConvertFault::Unreachable("no worker starts".to_owned()));
    rig.read()?;
    reopen(&rig.drawer);
    rig.kit.pool = Pool::start(THREADS, Arc::clone(&rig.kit.clock))?;
    Ok(rig)
}

fn windows(rig: &ReadingRig) -> impl Fn(&str) -> usize + Send + Sync + use<> {
    let drawer = Arc::clone(&rig.drawer);
    move |name| drawer.calls().iter().filter(|call| call.name == name).count()
}

fn finished(rig: &ReadingRig, clock: &Still) -> u64 {
    locked(&rig.heard).clear();
    clock.advance(Duration::from_secs(1));
    until(|| !locked(&rig.heard).is_empty());
    rig.pages_finished()
}

#[test]
fn a_page_that_comes_from_a_window_of_before_its_document_was_left_and_taken_up_again_counts_once() -> Tested {
    let clock = Arc::new(Still::default());
    let rig = held_undrawn(&clock, &[SCAN, TWIN], 10)?;
    rig.holding("all.aa", &[10])?;
    rig.kit.tree.put("deep/c.md", "a note that is read once the other scan was met");
    for name in [SCAN, TWIN] {
        rig.drawer.page(name, 9, DrawLot::Blank);
    }
    let met = Arc::new(AtomicBool::new(false));
    let (both, drawer) = (Arc::clone(&met), Arc::clone(&rig.drawer));
    rig.drawer.page(SCAN, 1, DrawLot::StopsOnce(ConvertFault::Changed("changed for a moment".to_owned())));
    let meanwhile = move || {
        until(|| both.load(Ordering::SeqCst));
        drawer.page(SCAN, 1, DrawLot::Like { file: "all.aa".to_owned(), number: 1 });
    };
    rig.drawer.at_page(SCAN, 1, Box::new(meanwhile));
    let drawn = windows(&rig);
    rig.drawer.at_page(SCAN, 9, Box::new(move || until(|| drawn(SCAN) > 2)));
    let ordered = windows(&rig);
    let source = Staged::over(&rig.kit.tree)
        .before_listing("deep", Box::new(move || until(|| ordered(SCAN) == 2)))
        .before_reading("deep/c.md", Box::new(move || met.store(true, Ordering::SeqCst)));
    let (report, finished) = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(Arc::new(source)).map_err(|failure| failure.to_string()));
        until(|| rig.drawer.given() == GIVEN || reading.is_finished());
        for _ in 0..2 {
            finished(&rig, &clock);
        }
        rig.line.let_go("all.aa", 10);
        until(|| held(&rig).is_ok_and(|held| held == [OTHER]) || reading.is_finished());
        let finished = finished(&rig, &clock);
        rig.line.let_go(OTHER, 1);
        ended(reading).map(|report| (report, finished))
    })?;
    assert_eq!((report.reading.entered, report.reading.left.count, finished), (all(11), 0, 10));
    let expected = [texts_of("all.aa", 1..=8), texts_of("all.aa", [10])].concat();
    assert_eq!((held(&rig)?, texts(&rig, TWIN)?), (Vec::new(), expected));
    Ok(())
}

#[test]
fn a_held_file_that_is_met_while_another_with_its_bytes_enters_without_a_page_more_enters_in_the_same_sync() -> Tested {
    let mut rig = ReadingRig { segment_rows: 1, ..twins([TWIN], 2)? };
    hold_drawn(&rig, &[("all.aa", 2)])?;
    twin(&rig, "other.aa", 2);
    rig.kit.tree.put("other.aa", "other bytes that show the same pages");
    rig.kit.tree.refuse(&["deep"]);
    assert_eq!((rig.read()?.reading.entered, held(&rig)?), (all(2), vec![TWIN.to_owned()]));
    rig.kit.tree.refuse(&[]);
    rig.kit.tree.put(SCAN, BYTES);
    for note in ["deep/c.md", "deep/d.md"] {
        rig.kit.tree.put(note, &format!("a note called {note}"));
    }
    rig.kit.pool = Pool::start(2, Arc::clone(&rig.kit.clock))?;
    let entering = stalled_write(&rig.kit.files.faults, "MANIFEST");
    let (enters, twin_met) = (Arc::clone(&entering), Arc::new(AtomicBool::new(false)));
    let (met, seen) = (Arc::clone(&twin_met), Arc::clone(&twin_met));
    let source = Staged::over(&rig.kit.tree)
        .before_listing("deep", Box::new(move || until(|| enters.met())))
        .before_reading("deep/c.md", Box::new(move || until(|| seen.load(Ordering::SeqCst))))
        .before_reading("deep/d.md", Box::new(move || met.store(true, Ordering::SeqCst)));
    let (drawn, looked_at) = (rig.drawer.calls().len(), asked(&rig).len());
    let report = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(Arc::new(source)).map_err(|failure| failure.to_string()));
        until(|| twin_met.load(Ordering::SeqCst) || reading.is_finished());
        entering.end();
        ended(reading)
    })?;
    assert_eq!((report.reading.held, held(&rig)?), (back(0, 0), Vec::new()));
    let windows: Vec<String> = rig.drawer.calls().split_off(drawn).into_iter().map(|call| call.name).collect();
    assert_eq!((windows, asked(&rig).len()), (Vec::new(), looked_at), "no page is drawn or read again");
    for file in [SCAN, TWIN] {
        assert_eq!(texts(&rig, file)?, texts_of("all.aa", 1..=2), "{file}");
    }
    Ok(())
}
