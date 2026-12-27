use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sift_encode::{Encoder, Running, Submitted, Urgency, WorkerFault};
use sift_proto::message::Model;
use sift_sync::control::{CONTROL, Judged, accompanied, vouched};
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::promise::Promised;
use sift_sync::report::Skipped;
use sift_sync::{Plan, Report};
use sift_testkit::encoder::{Fake, Manner, at_hand, times};
use sift_testkit::kit::Kit;

use crate::renewing::{Line, fake, synced as renewed};
use crate::support::{plan, put, run, tag, vectors};
use crate::withheld::leaked;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(5);
const KEPT: u32 = 64;
const REASON: &str = "the model gave no vector for a passage: words still find it, meaning does not";
const TOO_MANY: &str = "the model gave no vector for more than 100 passages, so none of them is left out: something is \
                        wrong with the model or with what it runs on; mend that, then sync again";
const UNWHOLE: &str = "the model answered with vectors that are missing, of another width, not numbers or not of length \
                       one: check the model folder, then sync again";

pub(crate) struct Synced {
    pub(crate) report: Report,
    pub(crate) fake: Arc<Fake>,
}

pub(crate) fn synced(kit: &Kit, manner: Manner, dimensions: Option<u32>) -> Result<Synced, Box<dyn std::error::Error>> {
    let fake = Arc::new(Fake::with("m", manner));
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let report = run(kit, Plan { encoder: Some(at_hand(encoder)), dimensions, ..plan(1_000, EVERY) })?;
    Ok(Synced { report, fake })
}

pub(crate) fn numberless() -> Manner {
    Manner { numberless: Some("void".to_owned()), ..Manner::default() }
}

fn hollow() -> Manner {
    Manner { hollow: Some("void".to_owned()), ..Manner::default() }
}

pub(crate) fn put_void(kit: &Kit, count: usize) {
    for number in 0..count {
        kit.tree.put(&format!("void/v{number:03}.txt"), &format!("void {} cargo", tag(number)));
    }
}

pub(crate) fn named(paths: &[&str]) -> Vec<Skipped> {
    paths.iter().map(|path| Skipped { path: (*path).to_owned(), reason: REASON.to_owned() }).collect()
}

pub(crate) fn blank_rows(kit: &Kit) -> Result<usize, Box<dyn std::error::Error>> {
    let io = kit.collection.bulk();
    let mut blank = 0_usize;
    for file in kit.collection.snapshot().parts().iter().flat_map(|part| part.vectors.iter()) {
        for row in 0..file.rows() {
            let one = row..row.saturating_add(1);
            let held = [file.bits(io, one.clone())?, file.codes(io, one)?].concat();
            blank = blank.saturating_add(usize::from(held.iter().all(|byte| *byte == 0)));
        }
    }
    Ok(blank)
}

#[test]
fn a_passage_whose_vector_is_no_number_is_reported_and_the_rest_of_the_sync_goes_on() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    put_void(&kit, 1);
    let Synced { report, .. } = synced(&kit, numberless(), None)?;
    assert_eq!((report.meaning, report.encoded, report.numberless), (None, 21, 1));
    assert_eq!(report.numberless_files, named(&["void/v000.txt"]));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (21, 1));
    assert_eq!(kit.found("void")?.len(), 1);
    let again = synced(&kit, numberless(), None)?;
    assert_eq!((again.report.encoded, again.report.numberless, again.fake.encoded().rows), (0, 0, 0));
    kit.tree.put("void/v000.txt", "a sound text now");
    let mended = synced(&kit, numberless(), None)?.report;
    assert_eq!((mended.encoded, mended.numberless), (1, 0));
    Ok(())
}

fn passing() -> Manner {
    Manner { passing: Some("void".to_owned()), ..Manner::default() }
}

#[test]
fn a_passage_without_a_vector_once_is_run_again_beside_a_control_and_gets_its_vector() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    put_void(&kit, 2);
    let Synced { report, fake } = synced(&kit, passing(), None)?;
    assert_eq!((report.meaning, report.encoded, report.numberless), (None, 22, 0));
    assert_eq!(report.retaken, 2);
    assert_eq!((report.numberless_files, vectors(&kit), blank_rows(&kit)?), (Vec::new(), 22, 0));
    for number in 0..20 {
        assert_eq!(times(&fake, &format!("ferry {} cargo", tag(number)))?, 1);
    }
    for number in 0..2 {
        assert_eq!(times(&fake, &format!("void {} cargo", tag(number)))?, 2);
    }
    assert_ne!(times(&fake, CONTROL)?, 0);
    Ok(())
}

#[test]
fn a_passage_without_a_vector_in_the_first_run_after_a_restart_is_run_again_too() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    put_void(&kit, 1);
    let ending = fake(Manner { ending_at: Some(0), ..Manner::default() });
    let report = renewed(&kit, &Line::of(vec![Ok(ending), Ok(fake(passing()))]))?;
    assert_eq!((report.meaning, report.restarts, report.numberless), (None, 1, 0));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (4, 0));
    Ok(())
}

#[test]
fn a_vector_whose_kept_dimensions_are_all_zero_is_a_passage_without_a_vector_too() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    put_void(&kit, 1);
    let cut = synced(&kit, hollow(), Some(KEPT))?.report;
    assert_eq!((cut.meaning, cut.encoded, cut.numberless, cut.retaken), (None, 21, 1, 0));
    assert_eq!(cut.numberless_files, named(&["void/v000.txt"]));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (21, 1));
    let whole = Kit::new()?;
    put(&whole, 0, 20);
    put_void(&whole, 1);
    assert_eq!(synced(&whole, hollow(), None)?.report.numberless, 0);
    assert_eq!(blank_rows(&whole)?, 0);
    Ok(())
}

#[test]
fn a_hundred_passages_without_a_vector_are_named_and_one_more_stops_the_encoding() -> Tested {
    let bearable = Kit::new()?;
    put(&bearable, 0, 400);
    put_void(&bearable, MOST_NUMBERLESS);
    let borne = synced(&bearable, numberless(), None)?.report;
    assert_eq!((borne.meaning, borne.numberless, borne.numberless_files.len()), (None, 100, MOST_NUMBERLESS));
    assert_eq!(vectors(&bearable), 500);
    let broken = Kit::new()?;
    put(&broken, 0, 400);
    put_void(&broken, MOST_NUMBERLESS.saturating_add(1));
    let stopped = synced(&broken, numberless(), None)?.report;
    assert_eq!(stopped.meaning.as_deref(), Some(TOO_MANY));
    assert_eq!((stopped.passages, stopped.numberless, stopped.numberless_files), (501, 0, Vec::new()));
    assert_eq!((blank_rows(&broken)?, leaked(&broken)?), (0, Vec::new()));
    let again = synced(&broken, numberless(), None)?.report;
    assert_eq!((again.meaning.as_deref(), again.numberless, blank_rows(&broken)?), (Some(TOO_MANY), 0, 0));
    let mended = synced(&broken, Manner::default(), None)?.report;
    assert_eq!((mended.meaning, mended.numberless), (None, 0));
    assert_eq!((vectors(&broken), blank_rows(&broken)?), (501, 0));
    Ok(())
}

#[test]
fn a_sync_with_nothing_but_passages_without_a_vector_tells_them_from_a_broken_model() -> Tested {
    let kit = Kit::new()?;
    put_void(&kit, 3);
    let report = synced(&kit, numberless(), None)?.report;
    assert_eq!((report.meaning, report.numberless, report.restarts), (None, 3, 0));
    assert_eq!(report.numberless_files, named(&["void/v000.txt", "void/v001.txt", "void/v002.txt"]));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (3, 3));
    Ok(())
}

#[test]
fn a_model_that_gives_no_vector_for_the_control_either_stops_the_encoding_and_marks_no_passage() -> Tested {
    let kit = Kit::new()?;
    let word = CONTROL.split(' ').next().ok_or("a word")?;
    kit.tree.put("a.txt", &format!("{word} amber"));
    kit.tree.put("b.txt", &format!("{word} cedar"));
    let broken = Manner { numberless: Some(word.to_lowercase()), ..Manner::default() };
    let report = synced(&kit, broken, None)?.report;
    assert_eq!((report.meaning.as_deref(), report.numberless, vectors(&kit)), (Some(UNWHOLE), 0, 0));
    Ok(())
}

struct Retiring {
    inner: Fake,
    reason: OnceLock<String>,
}

impl Running for Retiring {
    fn model(&self) -> &Model {
        self.inner.model()
    }

    fn broken(&self) -> Option<WorkerFault> {
        self.reason.get().cloned().map(WorkerFault::Ended)
    }
}

impl Encoder for Retiring {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        self.inner.submit(rows, urgency)
    }

    fn retire(&self, reason: &str) {
        self.reason.get_or_init(|| reason.to_owned());
    }
}

#[test]
fn a_model_that_gives_no_vector_for_the_control_is_let_go_and_the_next_sync_encodes_on_a_fresh_one() -> Tested {
    let kit = Kit::new()?;
    let word = CONTROL.split(' ').next().ok_or("a word")?;
    kit.tree.put("a.txt", &format!("{word} amber"));
    kit.tree.put("b.txt", &format!("{word} cedar"));
    let broken = Fake::with("m", Manner { numberless: Some(word.to_lowercase()), ..Manner::default() });
    let held = Arc::new(Retiring { inner: broken, reason: OnceLock::new() });
    let lent: Arc<dyn Encoder> = Arc::<Retiring>::clone(&held);
    let report = run(&kit, Plan { encoder: Some(at_hand(lent)), ..plan(1_000, EVERY) })?;
    assert_eq!(report.meaning.as_deref(), Some(UNWHOLE));
    assert_eq!(held.broken(), Some(WorkerFault::Ended(UNWHOLE.to_owned())));
    let next = synced(&kit, Manner::default(), None)?.report;
    assert_eq!((next.meaning, next.encoded, next.numberless, next.restarts), (None, 2, 0, 0));
    Ok(())
}

fn once_started() -> Arc<Line> {
    Line::of(vec![Ok(fake(numberless()))])
}

#[test]
fn a_passage_without_a_vector_that_is_alone_in_its_batch_does_not_stop_the_sync() -> Tested {
    let kit = Kit::new()?;
    put_void(&kit, 1);
    let report = renewed(&kit, &once_started())?;
    assert_eq!((report.meaning, report.numberless, report.restarts), (None, 1, 0));
    assert_eq!((report.numberless_files, vectors(&kit)), (named(&["void/v000.txt"]), 1));
    let again = renewed(&kit, &once_started())?;
    assert_eq!((again.meaning, again.encoded, again.restarts), (None, 0, 0));
    Ok(())
}

#[test]
fn a_batch_as_large_as_the_model_takes_without_one_sound_row_does_not_stop_the_sync() -> Tested {
    let kit = Kit::new()?;
    put_void(&kit, MOST_NUMBERLESS);
    let line: Arc<dyn Promised<dyn Encoder>> = once_started();
    let report = run(&kit, Plan { encoder: Some(line), ..plan(1_000, Duration::from_secs(60)) })?;
    assert_eq!((report.meaning, report.numberless, report.restarts, vectors(&kit)), (None, 100, 0, 100));
    Ok(())
}

#[test]
fn a_model_without_a_direction_in_the_kept_dimensions_leaves_no_passage_out() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("one.txt", "a model railway");
    kit.tree.put("two.txt", "a model ship");
    let flat = Manner { hollow: Some("model".to_owned()), ..Manner::default() };
    let report = synced(&kit, flat, Some(KEPT))?.report;
    assert_eq!((report.meaning.as_deref(), report.numberless, vectors(&kit)), (Some(UNWHOLE), 0, 0));
    Ok(())
}

#[test]
fn every_call_that_judges_rows_holds_a_control_whatever_their_number() -> Tested {
    let fake = Fake::new("m");
    let most = usize::try_from(fake.model().most_rows)?;
    let control = fake.tokens(CONTROL, false)?;
    for count in [0, 1, 62, 63, 64, 126, 127, 200] {
        let rows: Vec<Vec<u32>> = (1..=count).map(|row| vec![row]).collect();
        let sent = accompanied(&fake, &rows)?;
        assert!(sent.chunks(most).all(|call| call.last() == Some(&control)), "{count} rows");
        let judged: Vec<Judged> = sent.iter().map(|ids| (*ids == control).then(|| vec![1.0])).collect();
        assert_eq!(vouched(&fake, &judged, 1), Some(vec![None; rows.len()]), "{count} rows");
        let unsound: Vec<Judged> = sent.iter().map(|ids| (*ids != control).then(|| vec![1.0])).collect();
        assert_eq!(vouched(&fake, &unsound, 1).is_some(), count == 0, "{count} rows");
    }
    Ok(())
}
