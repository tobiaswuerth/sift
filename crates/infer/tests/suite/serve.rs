use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_infer::loaded::Loaded;
use sift_infer::serve::{QUEUED, REPORT_QUEUE, serve};
use sift_model::formula::Purpose;
use sift_model::package::Package;
use sift_proto::message::{Message, Model, Ticket, Timing, VERSION};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::common::{WIDTH, apart, model, row};

use crate::Tested;

const TOKEN: &str = "s3cret";

#[test]
fn the_inbox_and_report_queue_hold_at_most_the_stated_number_of_calls() {
    assert_eq!((QUEUED, REPORT_QUEUE), (8, 16));
}

fn described(package: &Package) -> Model {
    let formula = package.formula();
    Model {
        front: package.name(),
        weights: package.name(),
        width: formula.width,
        most_tokens: formula.most_tokens,
        most_rows: formula.most_rows(),
        ranks: formula.kind == Purpose::Ranking,
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

fn hello() -> Message {
    Message::Hello { version: VERSION, token: TOKEN.to_owned() }
}

const fn call(id: u64) -> Ticket {
    Ticket { id, urgent: false, budget_ms: 0 }
}

fn encoded(messages: &[Message]) -> Result<Vec<u8>, io::Error> {
    let mut wire = Vec::new();
    messages.iter().try_for_each(|message| send(&mut wire, message))?;
    Ok(wire)
}

fn replies(loaded: &Loaded, package: &Package, input: &[u8]) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    let mut output = Vec::new();
    serve(loaded, &described(package), TOKEN, &mut &*input, &mut output)?;
    let mut from = output.as_slice();
    let mut found = Vec::new();
    while let Some(message) = receive(&mut from)? {
        found.push(message);
    }
    Ok(found)
}

const fn failure(message: Option<&Message>) -> Option<(u64, &str)> {
    match message {
        Some(Message::Failed { id, reason }) => Some((*id, reason.as_str())),
        _ => None,
    }
}

const fn vectors(message: Option<&Message>) -> Option<(u64, u32, &[f32])> {
    match message {
        Some(Message::Vectors { id, width, values }) => Some((*id, *width, values.as_slice())),
        _ => None,
    }
}

struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_wrong_version_or_token_or_no_greeting_gets_failed_and_ends() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let later = Message::Encode { call: call(1), rows: vec![vec![1, 2]] };
    let wrong = [
        Message::Hello { version: VERSION + 1, token: TOKEN.to_owned() },
        Message::Hello { version: VERSION, token: "other".to_owned() },
        Message::Hello { version: VERSION, token: String::new() },
        Message::Bye,
    ];
    for greeting in wrong {
        let answered = replies(&loaded, &package, &encoded(&[greeting.clone(), later.clone()])?)?;
        assert_eq!(answered.len(), 1, "{greeting:?}");
        let (id, reason) = failure(answered.first()).ok_or("a failure")?;
        assert_eq!(id, 0);
        assert!(reason.contains("wrong token"), "{reason}");
    }
    for token in ["s3cre", "s3crett", "s3cret!", "S3cret"] {
        let greeting = Message::Hello { version: VERSION, token: token.to_owned() };
        let answered = replies(&loaded, &package, &encoded(&[greeting.clone(), later.clone()])?)?;
        assert_eq!(answered.len(), 1, "{greeting:?}");
        let (id, reason) = failure(answered.first()).ok_or("a failure")?;
        assert_eq!(id, 0);
        assert!(reason.contains("wrong token"), "{reason}");
    }
    let silent = replies(&loaded, &package, &[])?;
    assert_eq!(silent.len(), 1);
    assert_eq!(
        failure(silent.first()),
        Some((0, "the greeting names another protocol version or a wrong token: use the same sift on both ends"))
    );
    Ok(())
}

#[test]
fn a_greeting_that_arrives_too_slowly_is_an_error() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let mut from = Late;
    let mut output = Vec::new();
    let error = serve(&loaded, &described(&package), TOKEN, &mut from, &mut output).err().ok_or("a timeout")?;
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(output, Vec::<u8>::new());
    Ok(())
}

struct Late;

impl Read for Late {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::TimedOut.into())
    }
}

#[test]
fn the_right_greeting_gets_ready_and_a_clean_end_ends_the_session() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::ModernBert, Pooled::Mean)?;
    let answered = replies(&loaded, &package, &encoded(&[hello()])?)?;
    assert_eq!(answered, [Message::Ready(described(&package))]);
    Ok(())
}

#[test]
fn a_loaded_model_measures_the_shapes_of_a_timing_table_and_sends_it_ready() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let timing = loaded.measure(&Still::default())?;
    let formula = package.formula();
    assert_eq!(timing.shapes.len(), 6);
    for shape in &timing.shapes {
        assert!(shape.rows > 0 && shape.tokens > 0 && shape.micros > 0, "{shape:?}");
        assert!(shape.rows <= formula.most_rows() && shape.tokens <= formula.most_tokens, "{shape:?}");
    }
    let described = Model { timing, ..described(&package) };
    let mut output = Vec::new();
    serve(&loaded, &described, TOKEN, &mut encoded(&[hello()])?.as_slice(), &mut output)?;
    let mut from = output.as_slice();
    assert_eq!(receive(&mut from)?, Some(Message::Ready(described)));
    Ok(())
}

#[test]
fn a_loaded_ranking_model_measures_a_timing_table_too() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Ranker, Pooled::Mean)?;
    let timing = loaded.measure(&Still::default())?;
    let formula = package.formula();
    assert_eq!(timing.shapes.len(), 6);
    assert!(timing.shapes.iter().all(|shape| shape.rows > 0
        && shape.tokens > 0
        && shape.micros > 0
        && shape.rows <= formula.most_rows()
        && shape.tokens <= formula.most_tokens));
    Ok(())
}

#[test]
fn encode_gets_vectors_of_the_stated_width_with_the_calls_id() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let mut seeded = Seeded::new(9);
    let rows = vec![row(&mut seeded, 5)?, row(&mut seeded, 2)?];
    let ask = Message::Encode { call: Ticket { id: 41, urgent: true, budget_ms: 5 }, rows: rows.clone() };
    let answered = replies(&loaded, &package, &encoded(&[hello(), ask, Message::Bye])?)?;
    assert_eq!(answered.len(), 2);
    let (id, width, values) = vectors(answered.get(1)).ok_or("vectors")?;
    assert_eq!((id, usize::try_from(width)?, values.len()), (41, WIDTH, 2 * WIDTH));
    assert!(apart(values, &loaded.embed(&rows)?) < 1e-6);
    Ok(())
}

#[test]
fn rank_gets_scores_from_a_ranker_and_failed_from_an_embedder() -> Tested {
    let mut seeded = Seeded::new(10);
    let pairs = vec![row(&mut seeded, 4)?, row(&mut seeded, 4)?, row(&mut seeded, 4)?];
    let ask = Message::Rank { call: call(7), pairs: pairs.clone() };
    let (_folder, package, ranker) = model(TinyModel::Ranker, Pooled::Mean)?;
    let answered = replies(&ranker, &package, &encoded(&[hello(), ask.clone()])?)?;
    let Some(Message::Scores { id, values }) = answered.get(1) else { return Err("scores".into()) };
    assert_eq!((*id, values.len()), (7, 3));
    assert!(apart(values, &ranker.score(&pairs)?) < 1e-6);
    let (_other, other_package, embedder) = model(TinyModel::Qwen3, Pooled::Last)?;
    let refused = replies(&embedder, &other_package, &encoded(&[hello(), ask])?)?;
    let (refused_id, reason) = failure(refused.get(1)).ok_or("a failure")?;
    assert_eq!(refused_id, 7);
    assert!(reason.contains("does not rank"), "{reason}");
    Ok(())
}

fn rows(seeded: &mut Seeded, count: usize) -> Result<Vec<Vec<u32>>, std::num::TryFromIntError> {
    (0..count).map(|_| row(seeded, 3)).collect()
}

#[test]
fn a_call_over_the_rows_the_greeting_states_is_refused_and_one_at_the_limit_is_answered() -> Tested {
    let mut seeded = Seeded::new(12);
    let (_folder, package, ranker) = model(TinyModel::Ranker, Pooled::Mean)?;
    assert_eq!(described(&package).most_rows, 100);
    let over = Message::Rank { call: call(3), pairs: rows(&mut seeded, 101)? };
    let limit = Message::Rank { call: call(4), pairs: rows(&mut seeded, 100)? };
    let answered = replies(&ranker, &package, &encoded(&[hello(), over, limit])?)?;
    let refusal = "a call of 101 rows is more than the 100 this worker takes at once: split it into smaller calls";
    assert_eq!(failure(answered.get(1)), Some((3, refusal)));
    let Some(Message::Scores { id, values }) = answered.get(2) else { return Err("scores".into()) };
    assert_eq!((*id, values.len()), (4, 100));
    let (_other, embedding, embedder) = model(TinyModel::Qwen3, Pooled::Last)?;
    let many = Message::Encode { call: call(5), rows: rows(&mut seeded, 65)? };
    let refused = replies(&embedder, &embedding, &encoded(&[hello(), many])?)?;
    let more = "a call of 65 rows is more than the 64 this worker takes at once: split it into smaller calls";
    assert_eq!(failure(refused.get(1)), Some((5, more)));
    Ok(())
}

#[test]
fn any_other_message_gets_failed_and_the_session_goes_on() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Bert, Pooled::Mean)?;
    let stray = [
        hello(),
        Message::Ready(described(&package)),
        Message::Vectors { id: 3, width: 1, values: vec![1.0] },
        Message::Scores { id: 3, values: Vec::new() },
        Message::Failed { id: 3, reason: String::new() },
    ];
    let ask = Message::Encode { call: call(2), rows: vec![vec![1, 5, 2]] };
    let wire = [vec![hello()], stray.to_vec(), vec![ask]].concat();
    let answered = replies(&loaded, &package, &encoded(&wire)?)?;
    assert_eq!(answered.len(), 1 + stray.len() + 1);
    for each in answered.iter().skip(1).take(stray.len()) {
        assert_eq!(failure(Some(each)), Some((0, "only encode and rank are answered")));
    }
    assert_eq!(vectors(answered.last()).map(|(id, _, values)| (id, values.len())), Some((2, WIDTH)));
    Ok(())
}

#[test]
fn bye_ends_the_session_before_later_calls() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Mean)?;
    let ask = Message::Encode { call: call(1), rows: vec![vec![1, 2]] };
    let answered = replies(&loaded, &package, &encoded(&[hello(), Message::Bye, ask])?)?;
    assert_eq!(answered, [Message::Ready(described(&package))]);
    Ok(())
}

#[test]
fn a_call_the_model_cannot_run_gets_failed_and_the_next_call_is_answered() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let outside = Message::Encode { call: call(5), rows: vec![vec![1, 100_000, 2]] };
    let fine = Message::Encode { call: call(6), rows: vec![vec![1, 5, 2]] };
    let answered = replies(&loaded, &package, &encoded(&[hello(), outside, fine])?)?;
    assert_eq!(answered.len(), 3);
    assert_eq!(failure(answered.get(1)).map(|(id, _)| id), Some(5));
    assert_eq!(vectors(answered.get(2)).map(|(id, _, _)| id), Some(6));
    Ok(())
}

#[test]
fn a_session_cut_off_in_a_message_or_unable_to_write_is_an_error() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let mut wire = encoded(&[hello(), Message::Encode { call: call(1), rows: vec![vec![1, 2]] }])?;
    wire.truncate(wire.len() - 3);
    let mut output = Vec::new();
    let cut = serve(&loaded, &described(&package), TOKEN, &mut wire.as_slice(), &mut output);
    assert_eq!(cut.err().as_ref().map(io::Error::kind), Some(io::ErrorKind::UnexpectedEof));
    let greeting = encoded(&[hello()])?;
    let refused = serve(&loaded, &described(&package), TOKEN, &mut greeting.as_slice(), &mut Closed);
    assert_eq!(refused.err().as_ref().map(io::Error::kind), Some(io::ErrorKind::BrokenPipe));
    let wrong = encoded(&[Message::Bye])?;
    let failed = serve(&loaded, &described(&package), TOKEN, &mut wrong.as_slice(), &mut Closed);
    assert_eq!(failed.err().as_ref().map(io::Error::kind), Some(io::ErrorKind::BrokenPipe));
    Ok(())
}

#[derive(Default)]
struct Gate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

const GATED: Duration = Duration::from_secs(10);

struct Parted<'a> {
    first: &'a [u8],
    rest: &'a [u8],
    gate: Arc<Gate>,
}

impl Read for Parted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.first.is_empty() {
            return self.first.read(buf);
        }
        let opened = awaited(&self.gate.changed, locked(&self.gate.state), GATED, |(released, _)| !*released);
        if !opened.0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        drop(opened);
        let count = self.rest.read(buf)?;
        if count == 0 && !buf.is_empty() {
            locked(&self.gate.state).1 = true;
            self.gate.changed.notify_all();
        }
        Ok(count)
    }
}

struct Holding {
    written: Vec<u8>,
    flushes: usize,
    gate: Arc<Gate>,
}

impl Write for Holding {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes = self.flushes.saturating_add(1);
        if self.flushes == 2 {
            locked(&self.gate.state).0 = true;
            self.gate.changed.notify_all();
            let read = awaited(&self.gate.changed, locked(&self.gate.state), GATED, |(_, drained)| !*drained);
            if !read.1 {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(())
    }
}

#[test]
fn an_urgent_call_is_answered_before_the_bulk_calls_queued_ahead_of_it() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let mut seeded = Seeded::new(11);
    let mut bulk =
        |id| Ok::<_, Box<dyn std::error::Error>>(Message::Encode { call: call(id), rows: vec![row(&mut seeded, 3)?] });
    let mut messages = vec![hello()];
    for id in 1..=4 {
        messages.push(bulk(id)?);
    }
    let urgent = Ticket { id: 5, urgent: true, budget_ms: 0 };
    messages.push(Message::Encode { call: urgent, rows: vec![vec![1, 5, 2]] });
    let (first, rest) = (encoded(messages.get(..2).ok_or("two")?)?, encoded(messages.get(2..).ok_or("rest")?)?);
    let gate = Arc::new(Gate::default());
    let mut from = Parted { first: &first, rest: &rest, gate: Arc::clone(&gate) };
    let mut to = Holding { written: Vec::new(), flushes: 0, gate };
    serve(&loaded, &described(&package), TOKEN, &mut from, &mut to)?;
    let mut heard = to.written.as_slice();
    let mut ids = Vec::new();
    while let Some(message) = receive(&mut heard)? {
        ids.extend(vectors(Some(&message)).map(|(id, _, _)| id));
    }
    assert_eq!(ids, [1, 5, 2, 3, 4]);
    Ok(())
}
