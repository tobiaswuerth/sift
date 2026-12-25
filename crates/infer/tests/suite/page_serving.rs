use std::collections::BTreeSet;
use std::io::{self, Cursor, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::{PageEnd, PageTask};
use sift_infer::pages::PageServing;
use sift_infer::session::Breakdown;
use sift_proto::message::{Message, Model, ModelWork, Timing};
use sift_proto::page::Picture;
use sift_proto::reading::{MOST_SILENT, PageAtWork, PageMessage, PageText, ReadingPlaces, SIGN_EVERY};
use sift_proto::stream::receive;
use sift_testkit::clock::until;

use crate::Tested;
use crate::scripted::{BOUND, Pause, Scripted, UNFILLED, alone, page};
use crate::serve::{TOKEN, call, encoded, hello};
use crate::turns::Fed;

const LONGEST: u16 = 1_000;
const REACHED_WITHIN: Duration = Duration::from_secs(8);
const SELDOM: Duration = Duration::from_hours(1);
const AT_ONCE: Duration = Duration::from_micros(1);
const PAGES_IN_A_ROW: u64 = 60;
const UNLOOKED: &str = "a reading worker only looks at pages and takes them back";
const PAGE_TAKEN_BACK: &str = "the page was taken back before it was read";
const PLACELESS: &str = "every place of the reading worker is taken: send a page when one before it was answered";

pub(crate) fn reader(count: u32) -> Model {
    Model {
        front: ContentHash::of(b"a reading model"),
        weights: ContentHash::of(b"its weights"),
        width: 0,
        most_tokens: BOUND,
        most_rows: 1,
        work: ModelWork::Reads(ReadingPlaces { count, longest: LONGEST }),
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

pub(crate) fn look(id: u64, length: u32) -> Result<Message, Box<dyn std::error::Error>> {
    Ok(Message::Page(PageMessage::Look { id, task: PageTask::Page, picture: page(length)? }))
}

pub(crate) fn seen(id: u64, length: u32) -> Message {
    Message::Page(PageMessage::Seen { id, seen: PageText { text: alone(length), end: PageEnd::Whole } })
}

fn told(written: &[u8]) -> io::Result<Vec<Message>> {
    let (mut from, mut answers) = (Cursor::new(written), Vec::new());
    while let Some(answer) = receive(&mut from)? {
        answers.push(answer);
    }
    Ok(answers)
}

struct Shown {
    answers: Vec<Message>,
    ended: Result<(), String>,
    decoder: Scripted,
}

fn shown(mut decoder: Scripted, described: &Model, said: &[Message]) -> Result<Shown, Box<dyn std::error::Error>> {
    let (from, mut written) = (Cursor::new(encoded(said)?), Vec::new());
    let worker = PageServing { decoder: &mut decoder, described, journal: None, sign_every: SELDOM };
    let ended = worker.serve(TOKEN, from, &mut written).map_err(|error| error.to_string());
    Ok(Shown { answers: told(&written)?, ended, decoder })
}

#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<u8>>>);

impl Write for Kept {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.0).extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Kept {
    fn whole(&self) -> Vec<Message> {
        let (bytes, mut messages) = (locked(&self.0).clone(), Vec::new());
        let mut from = bytes.as_slice();
        while let Ok(Some(message)) = receive(&mut from) {
            messages.push(message);
        }
        messages
    }
}

struct Reading {
    feeding: Sender<Vec<u8>>,
    wanting: Arc<AtomicUsize>,
    sent: usize,
    serving: JoinHandle<Served>,
    so_far: Kept,
}

struct Served {
    decoder: Scripted,
    written: Vec<u8>,
    ended: io::Result<()>,
}

fn reading(decoder: Scripted, places: u32, sign_every: Duration) -> Result<Reading, Box<dyn std::error::Error>> {
    let (feeding, pieces) = channel();
    let wanting = Arc::new(AtomicUsize::new(0));
    let from = Fed { pieces, held: Cursor::default(), wanting: Arc::clone(&wanting) };
    let so_far = Kept::default();
    let mut written = so_far.clone();
    let serving = std::thread::Builder::new().spawn(move || {
        let (mut decoder, described) = (decoder, reader(places));
        let worker = PageServing { decoder: &mut decoder, described: &described, journal: None, sign_every };
        let ended = worker.serve(TOKEN, from, &mut written);
        let written = locked(&written.0).clone();
        Served { decoder, written, ended }
    })?;
    let mut reading = Reading { feeding, wanting, sent: 0, serving, so_far };
    reading.say(&hello())?;
    Ok(reading)
}

impl Reading {
    fn say(&mut self, message: &Message) -> Tested {
        self.feeding.send(encoded(std::slice::from_ref(message))?)?;
        self.sent = self.sent.saturating_add(1);
        until(|| self.wanting.load(Ordering::SeqCst) > self.sent);
        Ok(())
    }

    fn ended(self) -> Result<Served, Box<dyn std::error::Error>> {
        drop(self.feeding);
        self.serving.join().map_err(|panic| format!("the serving thread ended in a panic: {panic:?}").into())
    }
}

const fn signed(message: &Message) -> bool {
    matches!(message, Message::Page(PageMessage::Alive { .. }))
}

fn paused(at: u64, places: usize) -> (Arc<Pause>, Scripted) {
    let pause = Arc::new(Pause::default());
    let decoder = Scripted::of(places).pausing(at, &pause);
    (pause, decoder)
}

#[test]
fn a_reading_worker_says_its_places_and_reads_every_page_it_is_shown() -> Tested {
    let described = reader(3);
    let said = [hello(), look(1, 30)?, look(2, 2)?, look(3, 3)?, Message::Bye];
    let Shown { answers, ended, decoder } = shown(Scripted::of(3), &described, &said)?;
    assert_eq!(answers.first(), Some(&Message::Ready(reader(3))));
    for expected in [seen(1, 30), seen(2, 2), seen(3, 3)] {
        assert_eq!(answers.iter().filter(|answer| **answer == expected).count(), 1, "{answers:?}");
    }
    assert_eq!((answers.len(), ended, decoder.held()), (4, Ok(()), 0));
    Ok(())
}

#[test]
fn a_page_taken_back_under_way_is_answered_as_refused_once_and_its_place_is_freed() -> Tested {
    let (pause, decoder) = paused(1, 1);
    let mut reading = reading(decoder, 1, SELDOM)?;
    reading.say(&look(7, 50)?)?;
    assert!(!pause.reached.closed_after(REACHED_WITHIN));
    reading.say(&Message::Page(PageMessage::TakeBack { id: 7 }))?;
    pause.released.release();
    let served = reading.ended()?;
    let ended = served.ended.map_err(|error| error.to_string());
    let recalled = Message::Refused { id: 7, reason: PAGE_TAKEN_BACK.to_owned() };
    assert_eq!((told(&served.written)?, ended), (vec![Message::Ready(reader(1)), recalled], Ok(())));
    assert_eq!(served.decoder.freed, [0]);
    Ok(())
}

#[test]
fn signs_of_life_go_on_while_one_step_of_the_model_takes_long_and_tell_the_tokens_so_far() -> Tested {
    let (pause, decoder) = paused(3, 1);
    let mut reading = reading(decoder, 1, AT_ONCE)?;
    reading.say(&look(4, 5)?)?;
    assert!(!pause.reached.closed_after(REACHED_WITHIN));
    let sign = Message::Page(PageMessage::Alive { pages: vec![PageAtWork { id: 4, tokens: 3 }] });
    let signs = |kept: &Kept| kept.whole().iter().filter(|message| **message == sign).count();
    let before = signs(&reading.so_far);
    until(|| signs(&reading.so_far) > before.saturating_add(1));
    pause.released.release();
    let Served { written, ended, .. } = reading.ended()?;
    let answers = told(&written)?.into_iter().filter(|message| !signed(message)).collect::<Vec<_>>();
    assert_eq!((answers, ended.map_err(|error| error.kind())), (vec![Message::Ready(reader(1)), seen(4, 5)], Ok(())));
    Ok(())
}

#[test]
fn no_sign_of_life_names_a_page_after_its_answer_however_the_two_fall_together() -> Tested {
    let mut reading = reading(Scripted::of(1), 1, AT_ONCE)?;
    for id in 1..=PAGES_IN_A_ROW {
        reading.say(&look(id, 2)?)?;
        let answer = seen(id, 2);
        until(|| reading.so_far.whole().contains(&answer));
    }
    let (mut answered, mut signs) = (BTreeSet::new(), 0_usize);
    for message in told(&reading.ended()?.written)? {
        if let Message::Page(PageMessage::Seen { id, .. }) = &message {
            answered.insert(*id);
        }
        if let Message::Page(PageMessage::Alive { pages }) = &message {
            signs = signs.saturating_add(1);
            assert!(pages.iter().all(|page| !answered.contains(&page.id)), "{pages:?} after {answered:?}");
        }
    }
    assert_eq!((answered.len(), signs > 0), (usize::try_from(PAGES_IN_A_ROW)?, true));
    Ok(())
}

#[test]
fn an_engine_that_answers_the_signs_asks_nothing_by_it() -> Tested {
    let heard = Message::Page(PageMessage::Heard);
    let said = [hello(), heard.clone(), look(1, 2)?, heard.clone(), heard, Message::Bye];
    let Shown { answers, ended, .. } = shown(Scripted::of(1), &reader(1), &said)?;
    assert_eq!((answers, ended), (vec![Message::Ready(reader(1)), seen(1, 2)], Ok(())));
    Ok(())
}

#[test]
fn a_silent_end_misses_many_signs_before_it_counts_as_gone() {
    assert_eq!((SIGN_EVERY, MOST_SILENT), (Duration::from_secs(1), Duration::from_secs(30)));
}

#[test]
fn a_picture_too_large_and_a_page_beyond_the_places_are_refused_and_the_page_at_work_is_read() -> Tested {
    let (pause, decoder) = paused(0, 1);
    let mut reading = reading(decoder, 1, SELDOM)?;
    reading.say(&look(9, 1_001)?)?;
    let tall = Picture::new(3, u32::from(LONGEST), vec![0; usize::from(LONGEST).saturating_mul(9)])?;
    reading.say(&Message::Page(PageMessage::Look { id: 1, task: PageTask::Figure, picture: tall }))?;
    assert!(!pause.reached.closed_after(REACHED_WITHIN));
    reading.say(&look(2, 2)?)?;
    pause.released.release();
    let Served { written, .. } = reading.ended()?;
    let large = "a page of 1001 pixels on its longer side is more than the 1000 this worker reads".to_owned();
    let expected = [
        Message::Ready(reader(1)),
        Message::Refused { id: 9, reason: large },
        Message::Refused { id: 2, reason: PLACELESS.to_owned() },
        seen(1, 3),
    ];
    assert_eq!(told(&written)?, expected);
    Ok(())
}

#[test]
fn what_a_caller_sends_beyond_the_room_waits_its_turn_and_nothing_of_it_is_lost() -> Tested {
    let (pause, decoder) = paused(0, 1);
    let mut reading = reading(decoder, 1, SELDOM)?;
    reading.say(&look(1, 1)?)?;
    assert!(!pause.reached.closed_after(REACHED_WITHIN));
    let unasked = Message::Encode { call: call(9), rows: vec![vec![1]] };
    reading.say(&unasked)?;
    reading.say(&unasked)?;
    reading.feeding.send(encoded(&[unasked.clone(), unasked])?)?;
    pause.released.release();
    let served = reading.ended()?;
    let unlooked = Message::Failed { id: 0, reason: UNLOOKED.to_owned() };
    let expected =
        [Message::Ready(reader(1)), unlooked.clone(), unlooked.clone(), seen(1, 1), unlooked.clone(), unlooked];
    assert_eq!((told(&served.written)?, served.ended.map_err(|error| error.to_string())), (expected.to_vec(), Ok(())));
    Ok(())
}

#[test]
fn an_input_that_breaks_ends_the_reading_with_its_error() -> Tested {
    let (described, mut decoder) = (reader(1), Scripted::of(1));
    let mut said = encoded(&[hello()])?;
    said.extend([0xff; 24]);
    let mut written = Vec::new();
    let worker = PageServing { decoder: &mut decoder, described: &described, journal: None, sign_every: SELDOM };
    let ended = worker.serve(TOKEN, Cursor::new(said), &mut written).map_err(|error| error.kind());
    assert_eq!((ended, told(&written)?), (Err(io::ErrorKind::InvalidData), vec![Message::Ready(described)]));
    Ok(())
}

struct Closing {
    left: usize,
}

impl Write for Closing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let taken = buf.len().min(self.left);
        self.left = self.left.saturating_sub(taken);
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_caller_that_is_gone_ends_the_reading_and_no_page_stays_in_a_place() -> Tested {
    let (described, mut decoder) = (reader(2), Scripted::of(2));
    let said = Cursor::new(encoded(&[hello(), look(1, 50)?, look(2, 60)?])?);
    let mut to = Closing { left: encoded(&[Message::Ready(described.clone())])?.len() };
    let worker = PageServing { decoder: &mut decoder, described: &described, journal: None, sign_every: SELDOM };
    let ended = worker.serve(TOKEN, said, &mut to).map_err(|error| error.kind());
    assert_eq!((ended, decoder.held()), (Err(io::ErrorKind::BrokenPipe), 0));
    Ok(())
}

#[test]
fn a_step_that_fails_is_answered_as_failed_and_a_picture_that_is_not_taken_in_as_refused() -> Tested {
    let described = reader(1);
    let broken = Scripted::of(1).breaking(2);
    let failed = shown(broken, &described, &[hello(), look(1, 5)?])?;
    let number = Message::Failed { id: 1, reason: Breakdown::Number.to_string() };
    assert_eq!((failed.answers, failed.ended), (vec![Message::Ready(described.clone()), number], Ok(())));
    let refused = shown(Scripted::of(1), &described, &[hello(), look(6, UNFILLED)?])?;
    let long = Message::Refused { id: 6, reason: Breakdown::Long { tokens: 777, most: 400 }.to_string() };
    assert_eq!((refused.answers, refused.decoder.held()), (vec![Message::Ready(described), long], 0));
    Ok(())
}

#[test]
fn what_is_no_page_to_look_at_is_answered_as_failed_and_the_worker_reads_on() -> Tested {
    let described = reader(1);
    let answer =
        Message::Page(PageMessage::Seen { id: 3, seen: PageText { text: String::new(), end: PageEnd::Whole } });
    let unheld = Message::Page(PageMessage::TakeBack { id: 99 });
    let said = [hello(), Message::Encode { call: call(9), rows: vec![vec![1]] }, answer, unheld, look(1, 2)?];
    let Shown { answers, ended, .. } = shown(Scripted::of(1), &described, &said)?;
    let unlooked = Message::Failed { id: 0, reason: UNLOOKED.to_owned() };
    assert_eq!(answers, [Message::Ready(described), unlooked.clone(), unlooked, seen(1, 2)]);
    assert_eq!(ended, Ok(()));
    Ok(())
}

#[test]
fn a_model_that_reads_no_pages_serves_none_and_a_wrong_token_is_refused() -> Tested {
    let embedding = Model { work: ModelWork::Embeds, ..reader(1) };
    let Shown { answers, ended, .. } = shown(Scripted::of(1), &embedding, &[hello(), look(1, 2)?])?;
    let unread = "this model reads no pages: start the worker with the package of a reading model".to_owned();
    assert_eq!((answers, ended), (Vec::new(), Err(unread)));
    let stranger =
        Message::Hello { version: sift_proto::message::VERSION, token: "another".to_owned(), allowance: None };
    let refused = shown(Scripted::of(1), &reader(1), &[stranger, look(1, 2)?])?;
    let told_so = refused.answers.iter().filter(|answer| matches!(answer, Message::Failed { id: 0, .. })).count();
    assert_eq!((told_so, refused.answers.len(), refused.ended), (1, 1, Ok(())));
    Ok(())
}

struct Vanishing {
    heard: Vec<u8>,
    left: usize,
}

impl Write for Vanishing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.heard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.left = self.left.checked_sub(1).ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(())
    }
}

#[test]
fn a_worker_without_a_page_gives_a_sign_of_life_by_which_it_learns_that_its_engine_is_gone() -> Tested {
    let (feeding, pieces) = channel();
    feeding.send(encoded(&[hello()])?)?;
    let from = Fed { pieces, held: Cursor::default(), wanting: Arc::default() };
    let (mut decoder, described) = (Scripted::of(1), reader(1));
    let (mut engine, sign_every) = (Vanishing { heard: Vec::new(), left: 2 }, AT_ONCE);
    let worker = PageServing { decoder: &mut decoder, described: &described, journal: None, sign_every };
    let ended = worker.serve(TOKEN, from, &mut engine).map_err(|error| error.kind());
    drop(feeding);
    assert_eq!(ended, Err(io::ErrorKind::BrokenPipe));
    let sign = Message::Page(PageMessage::Alive { pages: Vec::new() });
    assert_eq!(told(&engine.heard)?, [Message::Ready(described), sign.clone(), sign]);
    Ok(())
}
