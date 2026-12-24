use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::page::{PageEnd, PageTask};
use sift_core::wire::Damaged;
use sift_encode::reader::PageWorker;
use sift_encode::worker::Worker;
use sift_encode::{Greeting, PageReader, Running, Submitted, Urgency, Wires, WorkerFault};
use sift_proto::message::{Message, Model, ModelWork, Timing, VERSION};
use sift_proto::page::Picture;
use sift_proto::reading::{PageAtWork, PageMessage, PageText, ReadingPlaces};
use sift_proto::stream::{receive, send};
use sift_testkit::reader::{pictured, whole};
use sift_testkit::vouched;

use crate::written::{Recorder, Written};
use crate::{RIG_DEADLINE, TOKEN, Tested, greeting_then, joined, opened, patient, ready, remote, said};

const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";
const ALLOWANCE: u64 = 6 << 30;

type Told = Result<Vec<Message>, String>;

struct PipeTalk {
    heard: PipeReader,
    said: PipeWriter,
}

impl PipeTalk {
    fn hear(&mut self) -> Result<Message, String> {
        receive(&mut self.heard).map_err(|error| error.to_string())?.ok_or_else(|| "the link hung up".to_owned())
    }

    fn say(&mut self, message: &Message) -> Result<(), String> {
        send(&mut self.said, message).map_err(|error| error.to_string())
    }

    fn drain(mut self) -> Told {
        let mut seen = Vec::new();
        while let Some(message) = receive(&mut self.heard).map_err(|error| error.to_string())? {
            seen.push(message);
        }
        Ok(seen)
    }
}

fn front() -> ContentHash {
    ContentHash::of(b"a reading model")
}

fn reading(count: u32) -> Model {
    Model {
        front: front(),
        weights: front(),
        width: 0,
        most_tokens: 8192,
        most_rows: 1,
        work: ModelWork::Reads(ReadingPlaces { count, longest: 1540 }),
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

struct Scripted {
    worker: Result<PageWorker, WorkerFault>,
    script: JoinHandle<Told>,
}

impl Scripted {
    fn begin(model: Model, script: impl FnOnce(PipeTalk) -> Told + Send + 'static) -> std::io::Result<Self> {
        let (heard, to) = pipe()?;
        let (from, said) = pipe()?;
        let script = std::thread::spawn(move || {
            let mut talk = PipeTalk { heard, said };
            let hello = talk.hear()?;
            let greeted = Message::Hello { version: VERSION, token: TOKEN.to_owned(), allowance: Some(ALLOWANCE) };
            if hello != greeted {
                return Err(format!("another greeting: {hello:?}"));
            }
            talk.say(&Message::Ready(model))?;
            script(talk)
        });
        let greeting = Greeting { model: front(), token: TOKEN, allowance: Some(ALLOWANCE) };
        let worker = PageWorker::attended(Wires { to: Box::new(to), from: Box::new(from) }, &greeting, &patient());
        Ok(Self { worker, script })
    }

    fn ended(self) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
        drop(self.worker);
        Ok(self.script.join().map_err(|_panicked| "the scripted reader panicked")??)
    }
}

fn look(worker: &PageWorker, number: u32) -> Result<Submitted<PageText>, Box<dyn std::error::Error>> {
    Ok(worker.look(PageTask::Page, pictured("quay.pdf", number)?)?)
}

fn looked(id: u64, number: u32) -> Result<Message, Damaged> {
    let picture: Picture = pictured("quay.pdf", number)?;
    Ok(Message::Page(PageMessage::Look { id, task: PageTask::Page, picture }))
}

fn seen(id: u64, text: &str) -> Message {
    Message::Page(PageMessage::Seen { id, seen: PageText { text: text.to_owned(), end: PageEnd::Whole } })
}

#[test]
fn a_late_answer_of_a_page_taken_back_reaches_nobody_and_a_page_not_sent_yet_costs_no_message() -> Tested {
    let (telling, told) = channel();
    let scripted = Scripted::begin(reading(1), move |mut talk| {
        let mut heard = vec![talk.hear()?];
        telling.send(()).map_err(|error| error.to_string())?;
        heard.push(talk.hear()?);
        talk.say(&seen(1, "the page nobody wants"))?;
        heard.push(talk.hear()?);
        talk.say(&seen(3, "the page after"))?;
        heard.extend(talk.drain()?);
        Ok(heard)
    })?;
    let worker = scripted.worker.as_ref().map_err(Clone::clone)?;
    let first = look(worker, 1)?;
    told.recv_timeout(RIG_DEADLINE)?;
    drop(look(worker, 2)?);
    drop(first);
    assert_eq!(look(worker, 3)?.finish()?, whole("the page after"));
    assert_eq!((worker.at_work(), worker.broken()), (Vec::new(), None));
    let taken = Message::Page(PageMessage::TakeBack { id: 1 });
    assert_eq!(scripted.ended()?, [looked(1, 1)?, taken, looked(3, 3)?, Message::Bye]);
    Ok(())
}

#[test]
fn as_many_pages_are_sent_as_the_reader_has_places_and_the_next_one_after_an_answer() -> Tested {
    let (address, server) = remote(|mut talk| {
        talk.hear()?;
        talk.say(&Message::Ready(reading(3)))?;
        (0..3).try_for_each(|_| talk.hear().map(drop))?;
        for id in 1..=2_u64 {
            talk.say(&seen(id, &format!("page {id}")))?;
            talk.hear()?;
        }
        talk.say(&seen(3, "page 3"))?;
        talk.say(&seen(4, "page 4"))?;
        talk.say(&seen(5, "page 5"))?;
        talk.drain()
    })?;
    let stream = vouched::joined(&address)?;
    let (control, from) = (stream.clone(), stream.clone());
    let written = Written::holding(2);
    let wires = Wires { to: Box::new(Recorder::new(stream, &written)), from: Box::new(from) };
    let greeting = Greeting { model: front(), token: TOKEN, allowance: None };
    let worker = PageWorker::attended(wires, &greeting, &patient())?;
    let mut asked = vec![look(&worker, 1)?];
    assert!(written.held());
    for number in 2..=5 {
        asked.push(look(&worker, number)?);
    }
    written.release();
    for (number, page) in (1..).zip(asked) {
        assert_eq!(page.finish()?, whole(&format!("page {number}")));
    }
    control.cut();
    drop(worker);
    crate::finished(server)?;
    let groups = written.calls();
    let before_an_answer: Vec<u64> = groups.iter().skip(1).take(2).flatten().copied().collect();
    assert_eq!(before_an_answer, [1, 2, 3], "{groups:?}");
    Ok(())
}

#[test]
fn a_worker_that_reads_no_pages_or_runs_another_model_is_refused_as_a_reader() -> Tested {
    for work in [ModelWork::Embeds, ModelWork::Ranks] {
        let scripted = Scripted::begin(Model { work, ..reading(1) }, PipeTalk::drain)?;
        let fault = scripted.worker.as_ref().err().map(ToString::to_string);
        assert_eq!(
            fault.as_deref(),
            Some("the worker's model reads no pages: start it with the package of a reading model")
        );
        scripted.ended()?;
    }
    let other = Scripted::begin(Model { front: ContentHash::of(b"another"), ..reading(1) }, PipeTalk::drain)?;
    let fault = other.worker.as_ref().err().map(ToString::to_string);
    let said = "the worker runs another model than this one: give both the same model folder";
    assert_eq!(fault.as_deref(), Some(said));
    other.ended()?;
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(reading(1), crate::Talk::drain)?;
    assert_eq!(joined(&address, &package).err().as_deref(), Some(said));
    crate::finished(server)?;
    Ok(())
}

fn assert_ended_after(sent: Message, reason: &str) -> Tested {
    let scripted = Scripted::begin(reading(1), move |mut talk| {
        talk.hear()?;
        talk.say(&sent)?;
        talk.drain()
    })?;
    let worker = scripted.worker.as_ref().map_err(Clone::clone)?;
    assert_eq!(said(look(worker, 1)?.finish()).as_deref(), Some(reason));
    scripted.ended()?;
    Ok(())
}

#[test]
fn a_sign_of_a_page_that_is_not_out_and_a_message_only_the_engine_sends_end_the_reader() -> Tested {
    let sign = |id| Message::Page(PageMessage::Alive { pages: vec![PageAtWork { id, tokens: 3 }] });
    assert_ended_after(sign(2), UNASKED)?;
    assert_ended_after(Message::Page(PageMessage::TakeBack { id: 1 }), UNASKED)?;
    assert_ended_after(seen(2, "a page nobody asked for"), UNASKED)?;
    let scores = Message::Scores { id: 1, values: vec![0.5] };
    assert_ended_after(scores, "the model worker answered something else than the text of a page")
}

#[test]
fn an_embedding_worker_that_signs_like_a_reader_is_ended() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.hear()?;
        talk.say(&Message::Page(PageMessage::Alive { pages: Vec::new() }))?;
        talk.drain()
    })?;
    let worker: Worker = joined(&address, &package)?;
    let encoded = sift_encode::Encoder::encode(&worker, vec![vec![7]], Urgency::Within(Duration::from_secs(8)));
    assert_eq!(said(encoded).as_deref(), Some(UNASKED));
    drop(worker);
    crate::finished(server)?;
    Ok(())
}

#[test]
fn a_worker_that_reads_pages_is_refused_as_one_that_embeds() -> Tested {
    let (_folder, package) = opened(None)?;
    let work = ModelWork::Reads(ReadingPlaces { count: 2, longest: 1540 });
    let (address, server) = greeting_then(Model { work, ..ready(&package) }, crate::Talk::drain)?;
    let said = "the model reads pages, and one that embeds or ranks is needed here: name the package of such a model";
    assert_eq!(joined(&address, &package).err().as_deref(), Some(said));
    crate::finished(server)?;
    Ok(())
}
