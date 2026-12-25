use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::page::{PageEnd, PageTask};
use sift_core::time::{Clock, Deadline};
use sift_encode::reader::PageWorker;
use sift_encode::worker::RemoteWorker;
use sift_encode::{CROWDED, MOST_PENDING, PageReader, Running, Submitted, WorkerFault, WorkerPatience};
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_proto::message::ModelWork;
use sift_proto::page::Picture;
use sift_proto::reading::{PageText, ReadingPlaces};
use sift_testkit::clock::Still;
use sift_testkit::far_reader::listening;
use sift_testkit::memory::Memory;
use sift_testkit::reader::{
    PageLot, ReaderFake, become_folder, page_name, pictured, reading_model, sign_idle, sign_was_heard, whole,
};
use sift_testkit::reading_models::lay_stubs;
use sift_testkit::vouched::trusted;

use crate::{PATIENCE, SILENT, TOKEN, Tested, patient, said};

const BRIEF: Duration = Duration::from_millis(100);
const FILE: &str = "scans/quay.pdf";
const ENDED: &str = "the model worker did not answer within 20 s: it is ended";
const LEAST: Duration = Duration::from_nanos(1);
const LONGER_THAN_A_LOOK: Duration = Duration::from_millis(300);
const MOST_LOOKS: usize = 8000;
const MORE_THAN_A_PIPE_HOLDS: usize = 5000;

type Asked = Result<Submitted<PageText>, Box<dyn std::error::Error>>;

const fn places(count: u32) -> ReadingPlaces {
    ReadingPlaces { count, longest: 1540 }
}

fn asked_of(worker: &PageWorker, picture: Picture) -> Result<Submitted<PageText>, WorkerFault> {
    worker.look(PageTask::Page, picture)
}

fn held(fake: &ReaderFake, worker: &PageWorker, number: u32) -> Asked {
    let text = whole(&format!("text of page {number}"));
    Ok(asked_of(worker, fake.page(FILE, number, PageLot::Held(text))?)?)
}

fn read_soon(fake: &ReaderFake, worker: &PageWorker, number: u32) -> Asked {
    let text = whole(&format!("text of page {number}"));
    Ok(asked_of(worker, fake.page(FILE, number, PageLot::Read(text))?)?)
}

fn names(numbers: impl IntoIterator<Item = u32>) -> Vec<String> {
    numbers.into_iter().map(|number| page_name(FILE, number)).collect()
}

#[test]
fn a_page_goes_through_a_pipe_to_the_reader_and_comes_back_as_text() -> Tested {
    let fake = ReaderFake::with(places(4));
    let worker = fake.worker(&patient())?;
    assert_eq!((worker.places(), worker.model().front), (places(4), reading_model()));
    assert_eq!(worker.model().work, ModelWork::Reads(places(4)));
    let cut = PageText { text: "| a | b |".to_owned(), end: PageEnd::AtBound };
    let looped = PageText { text: "tide tide".to_owned(), end: PageEnd::InLoop };
    for (number, text) in [(1, whole("# Quay\n\nmarl")), (2, cut), (3, looped), (4, whole(""))] {
        let picture = fake.page(FILE, number, PageLot::Read(text.clone()))?;
        assert_eq!(asked_of(&worker, picture)?.finish()?, text);
    }
    let refused = asked_of(&worker, fake.page(FILE, 5, PageLot::Refused)?)?;
    assert_eq!(said(refused.finish()).as_deref(), Some("the fake reader refuses this page"));
    let unknown = asked_of(&worker, pictured("other.pdf", 1)?)?;
    assert_eq!(said(unknown.finish()).as_deref(), Some("the fake reader knows no such page"));
    assert_eq!((fake.asked(5), worker.broken()), (names(1..=5), None));
    Ok(())
}

#[test]
fn answers_in_reverse_order_reach_the_callers_that_asked() -> Tested {
    let fake = ReaderFake::with(places(3));
    let worker = fake.worker(&patient())?;
    let mut waiting = Vec::new();
    for number in 1..=3 {
        waiting.push((number, held(&fake, &worker, number)?));
    }
    assert_eq!(fake.asked(3), names(1..=3));
    while let Some((number, asked)) = waiting.pop() {
        fake.let_go(FILE, number);
        assert_eq!(asked.finish()?, whole(&format!("text of page {number}")));
        assert!(waiting.iter().all(|(_, other)| !other.arrived(Duration::ZERO)), "page {number}");
    }
    Ok(())
}

#[test]
fn a_page_beyond_two_rounds_of_the_places_is_refused_until_one_has_come() -> Tested {
    let fake = ReaderFake::with(places(2));
    let worker = fake.worker(&patient())?;
    let mut waiting = Vec::new();
    for number in 1..=4 {
        waiting.push(held(&fake, &worker, number)?);
    }
    assert_eq!(said(held(&fake, &worker, 5)).as_deref(), Some(CROWDED));
    assert_eq!(fake.asked(2), names(1..=2));
    fake.let_go(FILE, 1);
    assert_eq!(waiting.remove(0).finish()?, whole("text of page 1"));
    let last = held(&fake, &worker, 5)?;
    assert_eq!(fake.most_side_by_side(), 2);
    drop((waiting, last));
    Ok(())
}

#[test]
fn however_many_places_a_reader_has_no_more_than_64_pages_are_held_for_it() -> Tested {
    let fake = ReaderFake::with(places(40));
    let worker = fake.worker(&patient())?;
    let waiting = (0..).take(MOST_PENDING).map(|number| held(&fake, &worker, number)).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(said(held(&fake, &worker, 64)).as_deref(), Some(CROWDED));
    assert_eq!(fake.asked(40).len(), 40);
    drop(waiting);
    Ok(())
}

#[test]
fn a_page_taken_back_frees_its_place_and_one_not_sent_yet_is_never_sent() -> Tested {
    let fake = ReaderFake::with(places(1));
    let worker = fake.worker(&patient())?;
    let first = held(&fake, &worker, 1)?;
    assert_eq!(fake.asked(1), names(1..=1));
    drop(read_soon(&fake, &worker, 2)?);
    let third = read_soon(&fake, &worker, 3)?;
    drop(first);
    assert_eq!(third.finish()?, whole("text of page 3"));
    assert_eq!((fake.asked(2), fake.most_side_by_side(), worker.broken()), (names([1, 3]), 1, None));
    Ok(())
}

struct Slow {
    fake: ReaderFake,
    worker: PageWorker,
    clock: Arc<Still>,
    page: Submitted<PageText>,
}

fn slow() -> Result<Slow, Box<dyn std::error::Error>> {
    let clock = Arc::new(Still::default());
    let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
    let fake = ReaderFake::with(places(1));
    let worker = fake.worker(&patience)?;
    let page = held(&fake, &worker, 1)?;
    assert_eq!(fake.asked(1), names(1..=1));
    Ok(Slow { fake, worker, clock, page })
}

fn tokens_told(slow: &Slow, tokens: u32) -> bool {
    slow.fake.sign(tokens);
    let told = || slow.worker.at_work().iter().map(|page| page.tokens).eq([tokens]);
    (0..MOST_LOOKS).any(|_| told() || slow.page.arrived(Duration::from_millis(1)))
}

#[test]
fn signs_of_life_keep_a_slow_page_from_ending_its_worker() -> Tested {
    let slow = slow()?;
    assert_eq!(slow.worker.at_work(), []);
    for tokens in 1..=5 {
        slow.clock.advance(PATIENCE.saturating_sub(LEAST));
        assert!(tokens_told(&slow, tokens), "{tokens}");
        assert!(!slow.page.arrived(LEAST), "{tokens}");
    }
    slow.fake.let_go(FILE, 1);
    assert_eq!(slow.page.finish()?, whole("text of page 1"));
    assert_eq!((slow.worker.at_work(), slow.worker.broken()), (Vec::new(), None));
    Ok(())
}

#[test]
fn who_waits_for_a_page_waits_as_long_as_its_reader_gives_signs_of_life() -> Tested {
    let fake = ReaderFake::with(places(2));
    let worker = fake.worker(&patient())?;
    let (page, other) = (held(&fake, &worker, 1)?, held(&fake, &worker, 2)?);
    assert_eq!(fake.asked(2), names(1..=2));
    let desk = &fake;
    let text = std::thread::scope(|scope| {
        scope.spawn(move || {
            assert!(!other.arrived(LONGER_THAN_A_LOOK));
            desk.let_go(FILE, 1);
        });
        page.finish()
    });
    assert_eq!((text?, worker.broken()), (whole("text of page 1"), None));
    Ok(())
}

#[test]
fn a_sign_of_life_of_a_reader_is_answered_with_and_without_a_page_at_work() -> Tested {
    let fake = ReaderFake::with(places(1));
    let worker = fake.worker(&patient())?;
    sign_idle(&fake);
    assert!(sign_was_heard(&fake));
    assert_eq!(worker.broken(), None);
    let slow = slow()?;
    assert!(tokens_told(&slow, 7));
    assert!(sign_was_heard(&slow.fake));
    slow.fake.end();
    Ok(())
}

#[test]
fn a_reader_on_another_machine_that_falls_silent_is_given_up_within_the_bound() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, folder) = (Memory::from(Arc::clone(&clock)), Path::new("reading"));
    lay_stubs(&files, folder, "one")?;
    let model = ReadingFolder::open(&files, folder, Trust::Name, Deadline::within(clock.as_ref(), PATIENCE))?;
    let fake = Arc::new(ReaderFake::with(places(1)));
    become_folder(&fake, &model);
    let served = listening(&fake, TOKEN)?;
    let remote = RemoteWorker::new(&served.address, TOKEN);
    let worker = PageWorker::joined_within(&remote, &model, &trusted()?, &patient(), BRIEF)?;
    let page = held(&fake, &worker, 1)?;
    let ended = "the link to the model worker broke off (it fell silent): ask again, and run the worker by hand if it \
                 breaks off again";
    assert_eq!(said(page.finish()).as_deref(), Some(ended));
    assert_eq!(worker.broken(), Some(WorkerFault::Ended(ended.to_owned())));
    Ok(())
}

#[test]
fn a_reader_silent_past_the_patience_is_ended_and_its_pages_with_it() -> Tested {
    let slow = slow()?;
    slow.clock.advance(PATIENCE.saturating_sub(LEAST));
    assert!(tokens_told(&slow, 7));
    slow.clock.advance(PATIENCE.saturating_sub(LEAST));
    assert!(!slow.page.arrived(LEAST));
    assert_eq!(slow.worker.broken(), None);
    slow.clock.advance(LEAST);
    assert_eq!(said(slow.page.finish()).as_deref(), Some(ENDED));
    assert_eq!(slow.worker.broken(), Some(WorkerFault::Ended(ENDED.to_owned())));
    Ok(())
}

#[test]
fn a_reader_whose_signs_name_no_page_or_no_further_token_is_ended_like_a_silent_one() -> Tested {
    let stuck: [fn(&Slow); 3] = [|slow| sign_idle(&slow.fake), |slow| slow.fake.sign(7), |slow| slow.fake.sign(6)];
    for (kind, sign) in stuck.into_iter().enumerate() {
        let slow = slow()?;
        assert!(tokens_told(&slow, 7));
        slow.clock.advance(PATIENCE);
        (0..MORE_THAN_A_PIPE_HOLDS).for_each(|_| sign(&slow));
        assert!(slow.page.arrived(LEAST), "{kind}");
        assert_eq!(said(slow.page.finish()).as_deref(), Some(ENDED), "{kind}");
    }
    Ok(())
}

#[test]
fn a_reader_that_counts_on_past_the_tokens_its_model_writes_is_ended_like_a_silent_one() -> Tested {
    let slow = slow()?;
    let most = slow.worker.model().most_tokens;
    assert!(tokens_told(&slow, most));
    slow.clock.advance(PATIENCE);
    (most..).skip(1).take(MORE_THAN_A_PIPE_HOLDS).for_each(|beyond| slow.fake.sign(beyond));
    assert!(slow.page.arrived(LEAST));
    assert_eq!(said(slow.page.finish()).as_deref(), Some(ENDED));
    Ok(())
}

#[test]
fn a_page_that_ends_the_worker_fails_and_a_worker_started_anew_reads_on() -> Tested {
    let fake = ReaderFake::with(places(2));
    let picture = fake.page(FILE, 1, PageLot::EndsOnce(whole("read at last")))?;
    let deadly = fake.page(FILE, 2, PageLot::Ends)?;
    let first = fake.worker(&patient())?;
    assert_eq!(asked_of(&first, picture.clone())?.finish(), Err(WorkerFault::Ended(SILENT.to_owned())));
    let second = fake.worker(&patient())?;
    assert_eq!(asked_of(&second, picture)?.finish()?, whole("read at last"));
    assert_eq!(asked_of(&second, deadly.clone())?.finish(), Err(WorkerFault::Ended(SILENT.to_owned())));
    let third = fake.worker(&patient())?;
    assert_eq!(asked_of(&third, deadly)?.finish(), Err(WorkerFault::Ended(SILENT.to_owned())));
    assert_eq!(fake.asked(4), names([1, 1, 2, 2]));
    Ok(())
}
