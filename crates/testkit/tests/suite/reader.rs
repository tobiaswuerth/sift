use std::sync::Arc;
use std::time::Duration;

use sift_core::page::PageTask;
use sift_encode::{PageReader, Running, WorkerPatience};
use sift_proto::reading::ReadingPlaces;
use sift_sync::promise::{Lent, Promised};
use sift_testkit::clock::Still;
use sift_testkit::reader::{
    FIGURE_AS_A_PAGE, PageLot, ReaderFake, describe_figure, figure_name, page_name, pictured, shown_as, whole,
};
use sift_testkit::reader_line::ReaderLine;

type Tested = Result<(), Box<dyn std::error::Error>>;

const PLACES: ReadingPlaces = ReadingPlaces { count: 1, longest: 1540 };
const PATIENCE: Duration = Duration::from_secs(20);

#[test]
fn the_picture_of_a_fake_page_tells_its_file_and_its_number() -> Tested {
    let picture = pictured("quay.pdf", 7)?;
    assert_eq!((picture.width(), picture.height(), picture.pixels().len()), (3, 3, 27));
    assert_eq!(pictured("quay.pdf", 7)?, picture);
    for other in [pictured("quay.pdf", 8)?, pictured("pier.pdf", 7)?] {
        assert_ne!(other, picture);
    }
    Ok(())
}

#[test]
fn a_silent_page_gives_its_place_to_nobody_until_the_worker_is_ended() -> Tested {
    let clock = Arc::new(Still::default());
    let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
    let fake = ReaderFake::with(PLACES);
    let worker = fake.worker(&patience)?;
    let silent = worker.look(PageTask::Page, fake.page("quay.pdf", 1, PageLot::Silent)?)?;
    assert_eq!(fake.asked(1), [page_name("quay.pdf", 1)]);
    fake.let_go("quay.pdf", 1);
    drop(silent);
    let next = worker.look(PageTask::Page, fake.page("quay.pdf", 2, PageLot::Read(whole("marl")))?)?;
    assert!(!next.arrived(Duration::from_millis(1)));
    clock.advance(PATIENCE);
    assert!(next.arrived(Duration::ZERO));
    let ended = "the model worker did not answer within 20 s: it is ended";
    assert_eq!(next.finish().map_err(|fault| fault.to_string()), Err(ended.to_owned()));
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ended));
    assert_eq!((fake.asked(0).len(), fake.most_side_by_side()), (1, 1));
    Ok(())
}

#[test]
fn a_page_let_go_after_its_reader_has_ended_is_answered_to_nobody() -> Tested {
    let fake = ReaderFake::with(ReadingPlaces { count: 2, ..PLACES });
    let patience = WorkerPatience { clock: Arc::new(Still::default()), most: PATIENCE };
    let first = fake.worker(&patience)?;
    let held = first.look(PageTask::Page, fake.page("quay.pdf", 1, PageLot::Held(whole("marl")))?)?;
    let deadly = first.look(PageTask::Page, fake.page("quay.pdf", 2, PageLot::Ends)?)?;
    let ended = "the model worker ended without an answer: run it by hand to see why";
    for page in [held, deadly] {
        assert_eq!(page.finish().map_err(|fault| fault.to_string()), Err(ended.to_owned()));
    }
    fake.let_go("quay.pdf", 1);
    let second = fake.worker(&patience)?;
    let again = second.look(PageTask::Page, fake.page("quay.pdf", 1, PageLot::Read(whole("marl")))?)?;
    assert_eq!(again.finish()?, whole("marl"));
    assert_eq!(fake.asked(3), [1, 2, 1].map(|number| page_name("quay.pdf", number)));
    Ok(())
}

#[test]
fn a_sign_of_life_given_after_the_worker_has_ended_is_said_to_nobody() -> Tested {
    let fake = ReaderFake::with(PLACES);
    let patience = WorkerPatience { clock: Arc::new(Still::default()), most: PATIENCE };
    let worker = fake.worker(&patience)?;
    let deadly = worker.look(PageTask::Page, fake.page("quay.pdf", 1, PageLot::Ends)?)?;
    let ended = "the model worker ended without an answer: run it by hand to see why";
    assert_eq!(deadly.finish().map_err(|fault| fault.to_string()), Err(ended.to_owned()));
    fake.sign(7);
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ended));
    assert_eq!(fake.asked(1), [page_name("quay.pdf", 1)]);
    Ok(())
}

#[test]
fn a_worker_asked_after_a_newer_one_was_started_answers_its_own_caller_and_not_the_newer_ones() -> Tested {
    let fake = ReaderFake::with(ReadingPlaces { count: 2, ..PLACES });
    let patience = WorkerPatience { clock: Arc::new(Still::default()), most: PATIENCE };
    let (first, second) = (fake.worker(&patience)?, fake.worker(&patience)?);
    let held = second.look(PageTask::Page, fake.page("quay.pdf", 1, PageLot::Held(whole("marl")))?)?;
    assert_eq!(fake.asked(1).len(), 1);
    let late = first.look(PageTask::Page, fake.page("quay.pdf", 2, PageLot::Read(whole("chalk")))?)?;
    assert_eq!(late.finish()?, whole("chalk"));
    fake.let_go("quay.pdf", 1);
    assert_eq!(held.finish()?, whole("marl"));
    assert_eq!((first.broken(), second.broken(), fake.most_side_by_side()), (None, None, 1));
    Ok(())
}

#[test]
fn a_line_whose_reader_greets_with_no_place_lends_none() {
    let patience = WorkerPatience { clock: Arc::new(Still::default()), most: PATIENCE };
    let line = ReaderLine::of(ReaderFake::with(ReadingPlaces { count: 0, ..PLACES }), patience);
    let lent = match line.lent(Duration::ZERO) {
        Lent::Failed(why) => why,
        Lent::Ready(_) | Lent::Loading => String::new(),
    };
    let damaged = "the link to the model worker broke off (a message arrived damaged: the bytes end early or hold a value \
                   out of range): ask again, and run the worker by hand if it breaks off again";
    assert_eq!((lent.as_str(), line.started()), (damaged, 0));
}

#[test]
fn a_figure_asked_for_as_a_page_is_refused_and_as_a_figure_is_read() -> Tested {
    let fake = ReaderFake::with(PLACES);
    let worker = fake.worker(&WorkerPatience { clock: Arc::new(Still::default()), most: PATIENCE })?;
    let name = figure_name("quay.pdf", 3, 1);
    describe_figure(&fake, name.clone(), PageLot::Read(whole("a chart")));
    let asked = |task| -> Result<Result<String, String>, Box<dyn std::error::Error>> {
        let seen = worker.look(task, shown_as(&name)?)?.finish();
        Ok(seen.map(|page| page.text).map_err(|fault| fault.to_string()))
    };
    assert_eq!(asked(PageTask::Page)?, Err(FIGURE_AS_A_PAGE.to_owned()));
    assert_eq!(asked(PageTask::Figure)?, Ok("a chart".to_owned()));
    assert_eq!(fake.asked(1), [name]);
    Ok(())
}
