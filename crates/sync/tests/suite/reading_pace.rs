use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{ScopedJoinHandle, scope};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_proto::worker::ModelKind;
use sift_store::pages::readings_of;
use sift_store::readings::PictureAsked;
use sift_sync::Report;
use sift_sync::source::Source;
use sift_testkit::clock::{Still, until};
use sift_testkit::drawer::DrawLot;
use sift_testkit::encoder::at_hand;
use sift_testkit::gated::Gated;
use sift_testkit::memory::{stalled_read, stalled_write};
use tempfile::TempDir;

use crate::answering::{AgentSide, HANG, agent};
use crate::nested::Tested;
use crate::reading_rig::{Read, ReadingRig, all, asked, begun, ended, hash_shown, held, picture_of, stored};
use crate::unanswered::linked;

const HOUR: Duration = Duration::from_secs(3_600);
const SOON: Duration = Duration::from_millis(20);
const A_LOOK: Duration = Duration::from_millis(1);
const LATE: &str = "late.md";
const FEW_LOOKS: usize = 48;
const ROUNDS_OF_THE_READER: usize = 3;
const MANY_ROWS: usize = 100;
const SCANS: [&str; 9] = ["a.aa", "b.aa", "c.aa", "d.aa", "e.aa", "f.aa", "g.aa", "h.aa", "last.aa"];

struct Paced {
    rig: ReadingRig,
    clock: Arc<Still>,
}

impl Paced {
    fn of(scans: &[&str], segment_rows: usize) -> Tested<Self> {
        let clock = Arc::new(Still::default());
        let still: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
        let rig = ReadingRig {
            every: HOUR,
            most_looks: FEW_LOOKS,
            segment_rows,
            ..ReadingRig::timed(scans.len().max(2), still)?
        };
        for scan in scans {
            rig.scanned(scan, 1)?;
            rig.holding(scan, &[1])?;
        }
        rig.line.outliner.seam().crowd();
        Ok(Self { rig, clock })
    }

    fn until_all_wait_for_the_model(&self, scans: &[&str]) {
        until(|| !locked(&self.rig.settled).is_empty());
        self.until_the_first_is_written(scans);
    }

    fn read_once_the_words_are_told(&self) {
        until(|| !locked(&self.rig.words).is_empty());
        self.rig.line.outliner.seam().relieve();
    }

    fn until_the_first_is_written(&self, scans: &[&str]) {
        self.read_once_the_words_are_told();
        let first = |scan: &&str| steps_written(&self.rig, scan, 1).is_ok_and(|steps| steps == 1);
        until(|| asked(&self.rig).len() == scans.len() && scans.iter().any(first));
    }

    fn let_go_and_weave_slowly(&self, scan: &str, reading: &ScopedJoinHandle<'_, Read>) {
        let weaving = stalled_read(&self.rig.kit.files.faults, "pages/");
        self.rig.line.let_go(scan, 1);
        until(|| weaving.met());
        until_the_reader_went_round(&self.rig, reading);
        weaving.end();
    }

    fn states(&self) -> u64 {
        self.rig.kit.collection.snapshot().manifest().number
    }
}

fn until_the_reader_went_round(rig: &ReadingRig, reading: &ScopedJoinHandle<'_, Read>) {
    let rounds = rig.line.recall().looks().saturating_add(ROUNDS_OF_THE_READER);
    until(|| rig.line.recall().looks() > rounds || reading.is_finished());
}

fn steps_written(rig: &ReadingRig, file: &str, number: u32) -> Tested<usize> {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let picture = hash_shown(&picture_of(file, number)?);
    Ok(readings_of(snapshot.pages(), io, &PictureAsked { picture, readers: rig.model })?.len())
}

#[test]
fn scans_read_within_one_span_enter_as_one_state_once_it_is_over_and_the_last_enters_at_once() -> Tested {
    let paced = Paced::of(&SCANS, MANY_ROWS)?;
    let Paced { rig, clock } = &paced;
    let (last, others) = SCANS.split_last().ok_or("some scans")?;
    let (early, entering, report) = scope(|scope| {
        let reading = begun(scope, rig);
        paced.until_all_wait_for_the_model(&SCANS);
        let before = paced.states();
        for scan in others {
            rig.line.let_go(scan, 1);
        }
        until_the_reader_went_round(rig, &reading);
        let early = (held(rig)?.len(), paced.states() - before);
        let mut spans = 0;
        while held(rig)? != [*last] && !reading.is_finished() {
            spans += 1;
            clock.advance(HOUR);
            until_the_reader_went_round(rig, &reading);
        }
        let entering = [spans, paced.states() - before];
        rig.line.let_go(last, 1);
        Ok::<_, Box<dyn std::error::Error>>((early, entering, ended(reading)?))
    })?;
    assert_eq!(early, (SCANS.len(), 0), "nothing enters while more is read and the span is not over");
    assert!(entering.iter().all(|count| (1..=2).contains(count)), "eight scans took {entering:?} spans and states");
    assert_eq!(report.reading.entered, all(9));
    Ok(())
}

#[test]
fn a_sync_ends_at_once_though_its_last_scan_was_read_while_it_was_writing() -> Tested {
    for segment_rows in [1, MANY_ROWS] {
        let scans = ["a.aa", "b.aa"];
        let paced = Paced::of(&scans, segment_rows)?;
        let Paced { rig, clock } = &paced;
        let report = scope(|scope| {
            let reading = begun(scope, rig);
            paced.until_all_wait_for_the_model(&scans);
            let writing = stalled_write(&rig.kit.files.faults, "MANIFEST");
            rig.line.let_go("a.aa", 1);
            until_the_reader_went_round(rig, &reading);
            clock.advance(HOUR);
            until(|| writing.met());
            rig.line.let_go("b.aa", 1);
            until_the_reader_went_round(rig, &reading);
            writing.end();
            ended(reading)
        })?;
        assert_eq!(report.reading.entered, all(2), "{segment_rows}");
    }
    Ok(())
}

#[test]
fn the_first_that_is_read_of_a_scan_is_written_at_once_and_more_of_it_once_the_span_of_a_look_is_over() -> Tested {
    let paced = Paced::of(&["a.aa"], MANY_ROWS)?;
    let Paced { rig, clock } = &paced;
    rig.scanned("a.aa", 2)?;
    rig.holding("a.aa", &[1, 2])?;
    let (early, report) = scope(|scope| {
        let reading = begun(scope, rig);
        paced.read_once_the_words_are_told();
        until(|| (1..=2).any(|number| steps_written(rig, "a.aa", number).is_ok_and(|steps| steps == 1)));
        rig.line.let_go("a.aa", 1);
        until_the_reader_went_round(rig, &reading);
        let early = stored(rig, "a.aa", [1]).map_err(|failure| failure.to_string())?;
        clock.advance(HOUR);
        until(|| stored(rig, "a.aa", [1]).is_ok_and(|read| read.len() == 1));
        rig.line.let_go("a.aa", 2);
        ended(reading).map(|report| (early.len(), report))
    })?;
    assert_eq!((early, report.reading.entered), (0, all(2)));
    Ok(())
}

struct BesideAModel {
    _folder: TempDir,
    paced: Paced,
    answering: AgentSide,
}

fn beside_a_model(scans: &[&str]) -> Tested<BesideAModel> {
    let (folder, (site, answering)) = (tempfile::tempdir()?, agent(ModelKind::Embedding)?);
    let mut paced = Paced::of(scans, MANY_ROWS)?;
    paced.rig.encoder = Some(at_hand(linked(folder.path(), site)?));
    paced.rig.kit.tree.put("one.md", "a note about the ferry");
    Ok(BesideAModel { _folder: folder, paced, answering })
}

fn answer_all(answering: &mut AgentSide, reading: ScopedJoinHandle<'_, Read>) -> Tested<Report> {
    while !reading.is_finished() {
        if let Ok(call) = answering.calls.recv_timeout(A_LOOK) {
            answering.answer(&call)?;
        }
    }
    Ok(ended(reading)?)
}

#[test]
fn what_is_read_is_written_and_the_last_scan_enters_while_the_model_of_the_meaning_holds_its_call() -> Tested {
    let BesideAModel { paced, mut answering, .. } = beside_a_model(&["a.aa"])?;
    let rig = &paced.rig;
    let report = scope(|scope| {
        let reading = begun(scope, rig);
        let first = answering.calls.recv_timeout(HANG)?;
        paced.until_the_first_is_written(&["a.aa"]);
        paced.let_go_and_weave_slowly("a.aa", &reading);
        until(|| held(rig).is_ok_and(|held| held.is_empty()));
        answering.answer(&first)?;
        answer_all(&mut answering, reading)
    })?;
    assert_eq!((report.reading.entered, report.meaning), (all(1), None));
    Ok(())
}

#[test]
fn a_scan_read_a_span_after_the_last_write_enters_as_soon_as_its_words_are_there() -> Tested {
    let scans = ["a.aa", "b.aa"];
    let BesideAModel { paced, mut answering, .. } = beside_a_model(&scans)?;
    let Paced { rig, clock } = &paced;
    let report = scope(|scope| {
        let reading = begun(scope, rig);
        let first = answering.calls.recv_timeout(HANG)?;
        paced.until_the_first_is_written(&scans);
        clock.advance(HOUR);
        until(|| scans.iter().all(|scan| steps_written(rig, scan, 1).is_ok_and(|steps| steps == 1)));
        until_the_reader_went_round(rig, &reading);
        clock.advance(HOUR);
        paced.let_go_and_weave_slowly("a.aa", &reading);
        until(|| held(rig).is_ok_and(|held| held == ["b.aa"]));
        rig.line.let_go("b.aa", 1);
        answering.answer(&first)?;
        answer_all(&mut answering, reading)
    })?;
    assert_eq!((report.reading.entered, report.meaning), (all(2), None));
    Ok(())
}

#[test]
fn a_scan_enters_once_its_span_is_over_while_the_model_of_the_meaning_holds_its_call_and_more_is_read() -> Tested {
    for (every, passing) in [(HOUR, HOUR), (SOON, Duration::ZERO)] {
        let BesideAModel { mut paced, mut answering, .. } = beside_a_model(&["a.aa", "b.aa"])?;
        (paced.rig.every, paced.rig.most_looks) = (every, usize::MAX);
        let Paced { rig, clock } = &paced;
        let report = scope(|scope| {
            let reading = begun(scope, rig);
            let first = answering.calls.recv_timeout(HANG)?;
            paced.until_the_first_is_written(&["a.aa", "b.aa"]);
            rig.line.let_go("a.aa", 1);
            until_the_reader_went_round(rig, &reading);
            clock.advance(passing);
            until(|| held(rig).is_ok_and(|held| held == ["b.aa"]));
            rig.line.let_go("b.aa", 1);
            answering.answer(&first)?;
            answer_all(&mut answering, reading)
        })?;
        assert_eq!((report.reading.entered, report.meaning), (all(2), None), "{every:?}");
    }
    Ok(())
}

#[test]
fn a_scan_read_while_more_is_read_makes_no_state_of_the_vectors_made_so_far() -> Tested {
    let BesideAModel { paced, mut answering, .. } = beside_a_model(&["a.aa", "b.aa"])?;
    let rig = &paced.rig;
    rig.kit.tree.put("two.md", "another note about the harbour");
    let (made, report) = scope(|scope| {
        let reading = begun(scope, rig);
        let calls = [answering.calls.recv_timeout(HANG)?, answering.calls.recv_timeout(HANG)?];
        paced.until_the_first_is_written(&["a.aa", "b.aa"]);
        let before = paced.states();
        answering.answer(&calls[0])?;
        until_the_reader_went_round(rig, &reading);
        rig.line.let_go("a.aa", 1);
        until_the_reader_went_round(rig, &reading);
        let made = paced.states() - before;
        answering.answer(&calls[1])?;
        rig.line.let_go("b.aa", 1);
        Ok::<_, Box<dyn std::error::Error>>((made, answer_all(&mut answering, reading)?))
    })?;
    assert_eq!((made, report.reading.entered, report.meaning), (0, all(2), None));
    Ok(())
}

#[test]
fn the_words_are_told_while_a_page_is_not_read_yet_and_the_model_holds_passages_of_an_earlier_sync() -> Tested {
    let BesideAModel { mut paced, mut answering, .. } = beside_a_model(&[])?;
    let encoder = paced.rig.encoder.take();
    paced.rig.read()?;
    locked(&paced.rig.words).clear();
    paced.rig.encoder = encoder;
    let rig = &paced.rig;
    rig.scanned("a.aa", 1)?;
    rig.kit.tree.put(LATE, "a note that comes late");
    let gated = Arc::new(Gated::holding(Arc::clone(&rig.kit.tree), LATE));
    let source: Arc<dyn Source> = Arc::<Gated>::clone(&gated);
    let report = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(source).map_err(|failure| failure.to_string()));
        let first = answering.calls.recv_timeout(HANG)?;
        until(|| rig.drawer.given() == 1);
        gated.open();
        until(|| !locked(&rig.words).is_empty());
        rig.line.outliner.seam().relieve();
        answering.answer(&first)?;
        answer_all(&mut answering, reading)
    })?;
    assert_eq!((report.reading.entered, report.meaning), (all(1), None));
    Ok(())
}

#[test]
fn what_is_read_amid_the_words_of_other_files_makes_no_state_of_its_own() -> Tested {
    let paced = Paced::of(&["a.aa"], MANY_ROWS)?;
    let rig = &paced.rig;
    rig.kit.tree.put(LATE, "a note that comes late");
    let gated = Arc::new(Gated::holding(Arc::clone(&rig.kit.tree), LATE));
    let source: Arc<dyn Source> = Arc::<Gated>::clone(&gated);
    let (made, report) = scope(|scope| {
        let reading = scope.spawn(|| rig.read_from(source).map_err(|failure| failure.to_string()));
        until(|| rig.drawer.given() == 1);
        until_the_reader_went_round(rig, &reading);
        let before = paced.states();
        rig.line.outliner.seam().relieve();
        until(|| asked(rig).len() == 1);
        until_the_reader_went_round(rig, &reading);
        rig.line.let_go("a.aa", 1);
        until_the_reader_went_round(rig, &reading);
        let made = paced.states() - before;
        gated.open();
        ended(reading).map(|report| (made, report))
    })?;
    assert_eq!((made, report.added, report.reading.entered), (0, 2, all(1)));
    Ok(())
}

#[test]
fn a_scan_of_which_no_page_can_be_drawn_enters_once_the_span_is_over_though_nothing_was_read() -> Tested {
    let mut paced = Paced::of(&["a.aa", "b.aa"], MANY_ROWS)?;
    paced.rig.side_by_side = 2;
    let Paced { rig, clock } = &paced;
    let (written, drawn) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (waits, reached) = (Arc::clone(&written), Arc::clone(&drawn));
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    rig.drawer.at_page(
        "a.aa",
        1,
        Box::new(move || {
            until(|| waits.load(Ordering::SeqCst));
            reached.store(true, Ordering::SeqCst);
        }),
    );
    let report = scope(|scope| {
        let reading = begun(scope, rig);
        paced.read_once_the_words_are_told();
        until(|| steps_written(rig, "b.aa", 1).is_ok_and(|steps| steps == 1));
        written.store(true, Ordering::SeqCst);
        until(|| drawn.load(Ordering::SeqCst));
        until_the_reader_went_round(rig, &reading);
        clock.advance(HOUR);
        until(|| held(rig).is_ok_and(|held| held == ["b.aa"]));
        rig.line.let_go("b.aa", 1);
        ended(reading)
    })?;
    assert_eq!((report.reading.entered.read, report.reading.entered.refused), (1, 1));
    Ok(())
}
