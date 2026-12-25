use std::collections::VecDeque;
use std::error::Error;
use std::io;
use std::net::TcpListener;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::page::{PageEnd, PageTask};
use sift_core::time::Clock;
use sift_infer::listening::{CallerPatience, ModelReception};
use sift_infer::page_door::{READER_TURN, ReadingService, ReadyPlaces, SharedPlaces, accompanied};
use sift_infer::reading::{PagePlaces, PageStep};
use sift_infer::session::Breakdown;
use sift_infer::tether::{LOADING, RUNNING};
use sift_proto::message::{Message, Model, ModelWork};
use sift_proto::page::Picture;
use sift_proto::reading::{PageMessage, ReadingPlaces, SCAN_LONGEST};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::{Eventful, Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::vouched::joined;
use sift_tls::duplex::TlsLink;

use crate::Tested;
use crate::network::{Told, converse, door, heard, received_by};
use crate::page_serving::{look, reader, seen};
use crate::scripted::{Pause, Scripted, UNFILLED};
use crate::serve::hello;
use crate::tether::{A_MINUTE, Watched};

const EVENT_WITHIN: Duration = Duration::from_secs(8);
const BRIEF: Duration = Duration::from_millis(100);
const BIGGEST_SIDE: u32 = 2_048;
const READS_ELSEWHERE: &str =
    "the reading model on this address reads for another engine: ask again when that one has left";
const BROKEN: &str = "the model failed on this call: the log of the model worker on its own machine says why";

type Shelf = Arc<Mutex<VecDeque<Option<SharedPlaces>>>>;

struct ReadingDoor {
    address: String,
    told: Told,
    shelf: Shelf,
}

fn service(described: Model, shelf: &Shelf) -> Result<ReadingService, String> {
    let next = Arc::clone(shelf);
    ReadingService::load(Box::new(move || {
        let placed = locked(&next).pop_front().flatten().ok_or("no memory is left")?;
        Ok(ReadyPlaces { places: placed, described: described.clone() })
    }))
    .map_err(|fault| fault.to_string())
}

fn placed(places: impl PagePlaces + Send + 'static) -> SharedPlaces {
    Box::new(places)
}

fn shelved(places: Vec<Option<SharedPlaces>>) -> Shelf {
    Shelf::new(Mutex::new(places.into()))
}

fn opened(clock: Arc<dyn Clock>, places: Vec<Option<SharedPlaces>>) -> Result<ReadingDoor, Box<dyn Error>> {
    opened_with(clock, places, CallerPatience::default())
}

fn opened_with(
    clock: Arc<dyn Clock>,
    places: Vec<Option<SharedPlaces>>,
    patience: CallerPatience,
) -> Result<ReadingDoor, Box<dyn Error>> {
    let (told, shelf) = (Told::default(), shelved(places));
    let work = ModelWork::Reads(ReadingPlaces { count: 1, longest: SCAN_LONGEST });
    let reading = service(Model { work, ..reader(1) }, &shelf)?;
    let reception = ModelReception { patience, ..received_by(Box::new(reading), clock, told.log())? };
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    std::thread::spawn(move || reception.receive(&mut listener.incoming()));
    Ok(ReadingDoor { address, told, shelf })
}

struct BreakingOff;

impl PagePlaces for BreakingOff {
    fn fill(&mut self, _place: usize, _task: PageTask, _picture: &Picture) -> Result<(), Breakdown> {
        std::panic::resume_unwind(Box::new("the serving thread breaks off"))
    }

    fn step(&mut self, _at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown> {
        Err(Breakdown::Empty)
    }

    fn free(&mut self, _place: usize) {}
}

fn still() -> Arc<dyn Clock> {
    Arc::new(Still::default())
}

fn assert_greeted(address: &str) -> Result<TlsLink, Box<dyn Error>> {
    let mut link = joined(address)?;
    send(&mut link, &hello())?;
    assert!(matches!(receive(&mut link)?, Some(Message::Ready(_))));
    Ok(link)
}

fn answers(link: &mut TlsLink) -> io::Result<Vec<Message>> {
    let sign = |message: &Message| matches!(message, Message::Page(PageMessage::Alive { .. }));
    Ok(heard(link)?.into_iter().filter(|message| !sign(message)).collect())
}

fn read_page(address: &str, id: u64, length: u32) -> Result<Vec<Message>, Box<dyn Error>> {
    let mut link = assert_greeted(address)?;
    send(&mut link, &look(id, length)?)?;
    send(&mut link, &Message::Bye)?;
    Ok(answers(&mut link)?)
}

fn failed(id: u64, reason: &str) -> Message {
    Message::Failed { id, reason: reason.to_owned() }
}

#[test]
fn a_reading_worker_says_which_models_it_runs_beside_the_two_it_needs() {
    let told = [&[][..], &["a line model"], &["a line model", "a describing model"]].map(accompanied);
    assert_eq!(told, ["", ", with a line model", ", with a line model and a describing model"]);
}

#[test]
fn an_engine_that_is_gone_without_a_word_leaves_the_reader_to_the_next_with_its_page_dropped() -> Tested {
    let pause = Arc::new(Pause::default());
    let places = placed(Scripted::of(1).pausing(1, &pause));
    let patience = CallerPatience { silent: BRIEF, ..CallerPatience::default() };
    let door = opened_with(still(), vec![Some(places)], patience)?;
    let mut gone = assert_greeted(&door.address)?;
    send(&mut gone, &look(1, 40)?)?;
    assert!(!pause.reached.closed_after(EVENT_WITHIN));
    assert!(Latch::default().closed_after(BRIEF));
    pause.released.release();
    until(|| door.told.text().contains("counts as gone"));
    let why = "it fell silent, so its engine counts as gone, and the reading model is free for another";
    assert_eq!(door.told.text(), format!("sift-model: a caller was dropped: {why}\n"));
    assert_eq!(read_page(&door.address, 7, 3)?, [seen(7, 3)]);
    drop(gone);
    Ok(())
}

#[test]
fn a_reading_worker_reads_for_one_engine_at_a_time_and_tells_a_second_to_ask_again() -> Tested {
    let door = opened(still(), vec![Some(placed(Scripted::of(1)))])?;
    let mut first = assert_greeted(&door.address)?;
    assert_eq!(READER_TURN, Duration::from_secs(20));
    assert_eq!(converse(&door.address, &[hello()])?, [failed(0, READS_ELSEWHERE)]);
    assert_eq!(door.told.text(), "sift-model: a caller was turned away: the model reads for another engine\n");
    send(&mut first, &look(1, 2)?)?;
    send(&mut first, &Message::Bye)?;
    assert_eq!(answers(&mut first)?, [seen(1, 2)]);
    assert_eq!(read_page(&door.address, 1, 3)?, [seen(1, 3)]);
    Ok(())
}

#[test]
fn an_engine_that_waits_for_its_turn_is_served_once_the_one_before_it_has_left() -> Tested {
    let (leaving, left): (Sender<TlsLink>, _) = channel();
    let clock = Arc::new(Eventful::at_first_rest(Box::new(move || {
        let Ok(mut first) = left.recv_timeout(EVENT_WITHIN) else { return };
        send(&mut first, &Message::Bye).ok();
        heard(&mut first).ok();
    })));
    let door = opened(clock, vec![Some(placed(Scripted::of(1)))])?;
    leaving.send(assert_greeted(&door.address)?)?;
    let mut second = assert_greeted(&door.address)?;
    send(&mut second, &look(7, 1)?)?;
    send(&mut second, &Message::Bye)?;
    assert_eq!(answers(&mut second)?, [seen(7, 1)]);
    Ok(())
}

#[test]
fn a_page_of_the_most_pixels_reaches_a_listening_reading_worker() -> Tested {
    let door = opened(still(), vec![Some(placed(Scripted::of(1)))])?;
    let pixels = vec![0; usize::try_from(BIGGEST_SIDE.pow(2))?.saturating_mul(3)];
    let picture = Picture::new(BIGGEST_SIDE, BIGGEST_SIDE, pixels)?;
    let Message::Page(PageMessage::Look { id, task, .. }) = look(5, 1)? else { return Err("a look".into()) };
    let mut link = assert_greeted(&door.address)?;
    send(&mut link, &Message::Page(PageMessage::Look { id, task, picture }))?;
    send(&mut link, &Message::Bye)?;
    let read = answers(&mut link)?;
    let [Message::Page(PageMessage::Seen { id: 5, seen })] = read.as_slice() else {
        return Err(format!("{read:?}").into());
    };
    assert_eq!(seen.end, PageEnd::AtBound);
    Ok(())
}

#[test]
fn a_run_that_breaks_costs_its_page_and_the_next_engine_finds_the_model_loaded_anew() -> Tested {
    let places = vec![Some(placed(Scripted::of(1).breaking(0))), None, Some(placed(Scripted::of(1)))];
    let door = opened(still(), places)?;
    assert!(matches!(read_page(&door.address, 1, UNFILLED)?.as_slice(), [Message::Refused { id: 1, .. }]));
    assert_eq!(locked(&door.shelf).len(), 2);
    assert_eq!(read_page(&door.address, 2, 3)?, [failed(2, BROKEN)]);
    assert_eq!(converse(&door.address, &[hello()])?, [failed(0, BROKEN)]);
    let lines = ["a call was not answered: ", "the reading model was not loaded anew: no memory is left"];
    assert!(lines.iter().all(|line| door.told.text().contains(line)), "{}", door.told.text());
    assert_eq!((read_page(&door.address, 2, 3)?, locked(&door.shelf).len()), (vec![seen(2, 3)], 0));
    Ok(())
}

#[test]
fn a_serving_thread_that_breaks_off_leaves_the_door_open_and_the_model_is_loaded_anew() -> Tested {
    let door = opened(still(), vec![Some(placed(BreakingOff)), Some(placed(Scripted::of(1)))])?;
    let mut link = assert_greeted(&door.address)?;
    send(&mut link, &look(1, 2)?)?;
    assert_eq!(answers(&mut link)?, []);
    assert_eq!(read_page(&door.address, 1, 3)?, [seen(1, 3)]);
    assert_eq!(locked(&door.shelf).len(), 0);
    Ok(())
}

#[test]
fn a_listening_reading_worker_waits_for_pages_without_end_and_ends_itself_where_a_run_hangs() -> Tested {
    let (told, watched, pause) = (Told::default(), Arc::new(Watched::default()), Arc::new(Pause::default()));
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let door = door(clock, &told)?;
    let address = door.listener.local_addr()?.to_string();
    let hanging = service(reader(1), &shelved(vec![Some(placed(Scripted::of(1).pausing(0, &pause)))]))?;
    std::thread::spawn(move || door.serve(|| Ok::<_, io::Error>(hanging)));
    let announced = format!("sift-model: answering on {address} with cpu\n");
    until(|| told.text() == announced);
    assert!(watched.turned(LOADING.saturating_add(A_MINUTE)));
    let mut link = assert_greeted(&address)?;
    assert_eq!(told.text(), announced);
    send(&mut link, &look(1, 2)?)?;
    assert!(!pause.reached.closed_after(EVENT_WITHIN));
    watched.turn(RUNNING.saturating_add(A_MINUTE));
    until(|| {
        told.text().contains("a run of the model did not come to an end within 10 min: the program ends without it")
    });
    pause.released.release();
    Ok(())
}
