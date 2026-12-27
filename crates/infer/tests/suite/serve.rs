use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use sift_core::time::Clock;
use sift_infer::loaded::Loaded;
use sift_infer::serve::{ModelServing, QUEUED};
use sift_model::package::Package;
use sift_proto::message::{Message, Model, Ticket, Timing, VERSION};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{TinyModel, write};

use crate::rig::{WIDTH, apart, load, model, row, work_of};

use crate::Tested;

pub(crate) const TOKEN: &str = "s3cret";
const READ_AWAY_WITHIN: Duration = Duration::from_secs(8);

#[test]
fn the_inbox_holds_at_most_the_stated_number_of_calls() {
    assert_eq!(QUEUED, 8);
}

pub(crate) fn described(package: &Package) -> Model {
    let formula = package.formula();
    Model {
        front: package.name(),
        weights: package.name(),
        width: formula.width,
        most_tokens: formula.most_tokens,
        most_rows: formula.most_rows(),
        work: work_of(formula.kind),
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

pub(crate) fn hello() -> Message {
    Message::Hello { version: VERSION, token: TOKEN.to_owned(), allowance: None }
}

pub(crate) const fn call(id: u64) -> Ticket {
    Ticket { id, urgent: false, budget_ms: 0 }
}

pub(crate) fn encoded(messages: &[Message]) -> Result<Vec<u8>, io::Error> {
    let mut wire = Vec::new();
    messages.iter().try_for_each(|message| send(&mut wire, message))?;
    Ok(wire)
}

pub(crate) fn replies(
    loaded: &Loaded,
    package: &Package,
    input: &[u8],
) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    let Heard { answers, ended } = answered(loaded, &described(package), io::Cursor::new(input.to_vec()))?;
    ended?;
    Ok(answers)
}

pub(crate) struct Heard {
    pub(crate) answers: Vec<Message>,
    pub(crate) ended: io::Result<()>,
}

pub(crate) fn talked(
    loaded: &Loaded,
    described: &Model,
    from: impl Read + Send + 'static,
    to: &mut dyn Write,
) -> io::Result<()> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    ModelServing { model: loaded, described, clock: &clock, journal: None }.serve(TOKEN, from, to)
}

pub(crate) fn answered(loaded: &Loaded, described: &Model, from: impl Read + Send + 'static) -> io::Result<Heard> {
    let mut output = Vec::new();
    let ended = talked(loaded, described, from, &mut output);
    let mut written = output.as_slice();
    let mut answers = Vec::new();
    while let Some(message) = receive(&mut written)? {
        answers.push(message);
    }
    Ok(Heard { answers, ended })
}

pub(crate) const fn failure(message: Option<&Message>) -> Option<(u64, &str)> {
    match message {
        Some(Message::Failed { id, reason }) => Some((*id, reason.as_str())),
        _ => None,
    }
}

pub(crate) const fn refusal(message: Option<&Message>) -> Option<(u64, &str)> {
    match message {
        Some(Message::Refused { id, reason }) => Some((*id, reason.as_str())),
        _ => None,
    }
}

pub(crate) const fn vectors(message: Option<&Message>) -> Option<(u64, u32, &[f32])> {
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
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let later = Message::Encode { call: call(1), rows: vec![vec![1, 2]] };
    let wrong = [
        Message::Hello { version: VERSION + 1, token: TOKEN.to_owned(), allowance: None },
        Message::Hello { version: VERSION, token: "other".to_owned(), allowance: None },
        Message::Hello { version: VERSION, token: String::new(), allowance: None },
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
        let greeting = Message::Hello { version: VERSION, token: token.to_owned(), allowance: None };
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
        Some((
            0,
            "the greeting names another protocol version or a wrong token: use the same sift on both ends and the \
              token the worker was started with"
        ))
    );
    Ok(())
}

#[test]
fn a_greeting_longer_than_4_kib_is_refused_before_its_body_is_read() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let wire = encoded(&[Message::Hello { version: VERSION, token: "t".repeat(5000), allowance: None }])?;
    let taken = Arc::new(AtomicUsize::new(0));
    let from = Counted { from: io::Cursor::new(wire), taken: Arc::clone(&taken) };
    let mut output = Vec::new();
    let refused = talked(&loaded, &described(&package), from, &mut output).err().ok_or("it was greeted")?;
    assert_eq!(refused.to_string(), "a message larger than 4 KiB was announced");
    assert_eq!((taken.load(Ordering::SeqCst), output.len()), (16, 0));
    Ok(())
}

#[test]
fn a_greeting_that_arrives_too_slowly_is_an_error() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let mut output = Vec::new();
    let error = talked(&loaded, &described(&package), Late, &mut output).err().ok_or("a timeout")?;
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(output, Vec::<u8>::new());
    Ok(())
}

pub(crate) struct Counted {
    pub(crate) from: io::Cursor<Vec<u8>>,
    pub(crate) taken: Arc<AtomicUsize>,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(buf)?;
        self.taken.fetch_add(read, Ordering::SeqCst);
        Ok(read)
    }
}

struct Late;

impl Read for Late {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::TimedOut.into())
    }
}

#[test]
fn the_right_greeting_gets_ready_and_a_clean_end_ends_the_session() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::ModernBert)?;
    let answered = replies(&loaded, &package, &encoded(&[hello()])?)?;
    assert_eq!(answered, [Message::Ready(described(&package))]);
    Ok(())
}

#[test]
fn a_loaded_model_measures_the_shapes_of_a_timing_table_and_sends_it_ready() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let timing = loaded.measure(&Still::default())?;
    let formula = package.formula();
    assert_eq!(timing.shapes.len(), 6);
    for shape in &timing.shapes {
        assert!(shape.rows > 0 && shape.tokens > 0 && shape.micros > 0, "{shape:?}");
        assert!(shape.rows <= formula.most_rows() && shape.tokens <= formula.most_tokens, "{shape:?}");
    }
    let described = Model { timing, ..described(&package) };
    let mut output = Vec::new();
    talked(&loaded, &described, io::Cursor::new(encoded(&[hello()])?), &mut output)?;
    let mut from = output.as_slice();
    assert_eq!(receive(&mut from)?, Some(Message::Ready(described)));
    Ok(())
}

fn placed_in(kind: TinyModel, places: u32) -> Result<Loaded, Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let path = folder.path().join("config.json");
    let text = std::fs::read_to_string(&path)?;
    let stated = "\"max_position_embeddings\": ";
    std::fs::write(&path, text.replace(&format!("{stated}64"), &format!("{stated}{places}")))?;
    Ok(load(folder.path())?.1)
}

#[test]
fn a_timing_table_holds_the_shapes_the_model_can_take_with_the_time_each_took() -> Tested {
    const STEP: Duration = Duration::from_micros(3000);
    for (kind, places, longer) in [(TinyModel::Qwen3, 64, 64), (TinyModel::Ranker, 32, 32), (TinyModel::Qwen3, 8, 8)] {
        let clock = Ticking::default();
        clock.tick(STEP);
        let shapes = placed_in(kind, places)?.measure(&clock)?.shapes;
        let found: Vec<[u32; 3]> = shapes.iter().map(|shape| [shape.rows, shape.tokens, shape.micros]).collect();
        let wanted = [1, 8, 32].map(|rows| [[rows, 8, 3000], [rows, longer, 3000]]);
        assert_eq!(found, wanted.concat(), "{kind:?} {places}");
    }
    let shapes = placed_in(TinyModel::Qwen3, 5)?.measure(&Still::default())?.shapes;
    assert!(shapes.iter().all(|shape| (shape.tokens, shape.micros) == (5, 1)), "{shapes:?}");
    Ok(())
}

#[test]
fn a_loaded_ranking_model_measures_a_timing_table_too() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Ranker)?;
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
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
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
fn rank_gets_scores_from_a_ranker_and_a_refusal_from_an_embedder() -> Tested {
    let mut seeded = Seeded::new(10);
    let pairs = vec![row(&mut seeded, 4)?, row(&mut seeded, 4)?, row(&mut seeded, 4)?];
    let ask = Message::Rank { call: call(7), pairs: pairs.clone() };
    let (_folder, package, ranker) = model(TinyModel::Ranker)?;
    let answered = replies(&ranker, &package, &encoded(&[hello(), ask.clone()])?)?;
    let Some(Message::Scores { id, values }) = answered.get(1) else { return Err("scores".into()) };
    assert_eq!((*id, values.len()), (7, 3));
    assert!(apart(values, &ranker.score(&pairs)?) < 1e-6);
    let (_other, other_package, embedder) = model(TinyModel::Qwen3)?;
    let refused = replies(&embedder, &other_package, &encoded(&[hello(), ask])?)?;
    let (refused_id, reason) = refusal(refused.get(1)).ok_or("a refusal")?;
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
    let (_folder, package, ranker) = model(TinyModel::Ranker)?;
    assert_eq!(described(&package).most_rows, 100);
    let over = Message::Rank { call: call(3), pairs: rows(&mut seeded, 101)? };
    let limit = Message::Rank { call: call(4), pairs: rows(&mut seeded, 100)? };
    let answered = replies(&ranker, &package, &encoded(&[hello(), over, limit])?)?;
    let over_limit = "a call of 101 rows is more than the 100 this worker takes at once: split it into smaller calls";
    assert_eq!(refusal(answered.get(1)), Some((3, over_limit)));
    let Some(Message::Scores { id, values }) = answered.get(2) else { return Err("scores".into()) };
    assert_eq!((*id, values.len()), (4, 100));
    let (_other, embedding, embedder) = model(TinyModel::Qwen3)?;
    let many = Message::Encode { call: call(5), rows: rows(&mut seeded, 65)? };
    let refused = replies(&embedder, &embedding, &encoded(&[hello(), many])?)?;
    let more = "a call of 65 rows is more than the 64 this worker takes at once: split it into smaller calls";
    assert_eq!(refusal(refused.get(1)), Some((5, more)));
    Ok(())
}

#[test]
fn any_other_message_gets_failed_and_the_session_goes_on() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::ModernBert)?;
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

struct ReadToItsEnd {
    wire: io::Cursor<Vec<u8>>,
    ends: Sender<()>,
}

impl Read for ReadToItsEnd {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.wire.read(buf)?;
        if read == 0 {
            self.ends.send(()).map_err(io::Error::other)?;
        }
        Ok(read)
    }
}

#[test]
fn bye_ends_the_session_before_later_calls_and_what_came_behind_it_is_read_away() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let ask = Message::Encode { call: call(1), rows: vec![vec![1, 2]] };
    let (ends, ended) = channel();
    let wire = io::Cursor::new(encoded(&[hello(), Message::Bye, ask])?);
    let Heard { answers, ended: served } = answered(&loaded, &described(&package), ReadToItsEnd { wire, ends })?;
    served?;
    assert_eq!(answers, [Message::Ready(described(&package))]);
    let read_away = [ended.recv_timeout(READ_AWAY_WITHIN), ended.recv_timeout(READ_AWAY_WITHIN)];
    assert_eq!(read_away, [Ok(()), Ok(())], "once with the call behind the goodbye, once with nothing left");
    Ok(())
}

#[test]
fn a_session_cut_off_in_a_message_or_unable_to_write_is_an_error() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let mut wire = encoded(&[hello(), Message::Encode { call: call(1), rows: vec![vec![1, 2]] }])?;
    wire.truncate(wire.len() - 3);
    let mut output = Vec::new();
    let cut = talked(&loaded, &described(&package), io::Cursor::new(wire), &mut output);
    assert_eq!(cut.err().as_ref().map(io::Error::kind), Some(io::ErrorKind::UnexpectedEof));
    let greeting = encoded(&[hello()])?;
    let refused = talked(&loaded, &described(&package), io::Cursor::new(greeting), &mut Closed);
    assert_eq!(refused.err().as_ref().map(io::Error::kind), Some(io::ErrorKind::BrokenPipe));
    let wrong = encoded(&[Message::Bye])?;
    let failed = talked(&loaded, &described(&package), io::Cursor::new(wrong), &mut Closed);
    assert_eq!(failed.err().as_ref().map(io::Error::kind), Some(io::ErrorKind::BrokenPipe));
    Ok(())
}
