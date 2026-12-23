mod abandon;
mod apart;
mod bounds;
mod depth;
mod hangup;
mod link;
mod roles;
mod scripted;
mod written;
mod closed;
mod silent;
mod stubborn;

use std::io;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_encode::worker::{Program, RemoteWorker, Worker, WorkerDevice};
use sift_encode::{Encoder, Running, Urgency, WorkerFault, WorkerPatience};
use sift_model::package::{Package, Trust};
use sift_proto::message::{Message, Model, Timing, VERSION};
use sift_proto::stream::{receive, send};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;
use sift_testkit::tiny::{Pooled, TinyModel, id, packaged_with};
use tempfile::TempDir;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Seen = Result<Vec<Message>, String>;

pub(crate) const TOKEN: &str = "s3cret";
pub(crate) const PATIENCE: Duration = Duration::from_secs(20);
pub(crate) const RIG_DEADLINE: Duration = Duration::from_secs(8);
pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";

pub(crate) struct Talk {
    pub(crate) stream: TcpStream,
    seen: Vec<Message>,
}

pub(crate) struct Remote {
    handle: JoinHandle<Seen>,
    done: Arc<Latch>,
}

struct Releasing {
    done: Arc<Latch>,
}

impl Drop for Releasing {
    fn drop(&mut self) {
        self.done.release();
    }
}

pub(crate) fn within(most: Duration) -> WorkerPatience {
    WorkerPatience { clock: Arc::new(Still::default()), most }
}

pub(crate) fn patient() -> WorkerPatience {
    within(PATIENCE)
}

fn explained(error: &io::Error) -> String {
    if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) {
        format!("the fake worker waited {} ms for the next message or the link to hang up", RIG_DEADLINE.as_millis())
    } else {
        error.to_string()
    }
}

impl Talk {
    pub(crate) fn hear(&mut self) -> Result<Option<Message>, String> {
        let heard = receive(&mut self.stream).map_err(|error| explained(&error))?;
        self.seen.extend(heard.clone());
        Ok(heard)
    }

    pub(crate) fn say(&mut self, message: &Message) -> Result<(), String> {
        send(&mut self.stream, message).map_err(|error| error.to_string())
    }

    pub(crate) fn drain(mut self) -> Seen {
        while self.hear()?.is_some() {}
        Ok(self.seen)
    }
}

pub(crate) fn opened(prompts: Option<(&str, &str)>) -> Result<(TempDir, Package), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let (query, passage) = prompts.unwrap_or(("", ""));
    let path = packaged_with(folder.path(), TinyModel::Qwen3, Pooled::Last, query, passage)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let opened = Package::open(&Disk::from(clock), &path, Trust::Contents, deadline)?;
    Ok((folder, opened))
}

pub(crate) fn ready(package: &Package) -> Model {
    Model {
        front: package.name(),
        weights: package.name(),
        width: 3,
        most_tokens: package.formula().most_tokens,
        most_rows: package.formula().most_rows(),
        ranks: false,
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

pub(crate) fn remote(script: impl FnOnce(Talk) -> Seen + Send + 'static) -> Result<(String, Remote), io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let done = Arc::new(Latch::default());
    let finishing = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let _releasing = Releasing { done: finishing };
        let (stream, _) = listener.accept().map_err(|error| error.to_string())?;
        stream.set_read_timeout(Some(RIG_DEADLINE)).map_err(|error| error.to_string())?;
        script(Talk { stream, seen: Vec::new() })
    });
    Ok((address, Remote { handle, done }))
}

pub(crate) fn greeting_then(
    model: Model,
    rest: impl FnOnce(Talk) -> Seen + Send + 'static,
) -> Result<(String, Remote), io::Error> {
    remote(move |mut talk| {
        talk.hear()?;
        talk.say(&Message::Ready(model))?;
        rest(talk)
    })
}

pub(crate) fn finished(server: Remote) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    if server.done.closed_after(RIG_DEADLINE) {
        return Err(format!(
            "the fake worker did not finish within {} ms: the worker did not hang the link up or stopped answering",
            RIG_DEADLINE.as_millis()
        )
        .into());
    }
    Ok(server.handle.join().map_err(|_panicked| "the fake worker panicked")??)
}

pub(crate) fn joined(address: &str, package: &Package) -> Result<Worker, String> {
    RemoteWorker::new(address, TOKEN).joined(package, &patient()).map_err(|fault| fault.to_string())
}

pub(crate) fn refusal(address: &str, package: &Package) -> Result<String, Box<dyn std::error::Error>> {
    Ok(joined(address, package).err().ok_or("the worker was accepted")?)
}

pub(crate) fn marked(id: u64, rows: &[Vec<u32>]) -> Result<Vec<f32>, String> {
    let mut values = Vec::new();
    for row in rows {
        let first = row.first().ok_or("an empty row")?;
        let small = |number: u64| u16::try_from(number).map(f32::from).map_err(|error| error.to_string());
        values.extend([small(id)?, small(u64::from(*first))?, 0.0]);
    }
    Ok(values)
}

pub(crate) fn said<T>(result: Result<T, WorkerFault>) -> Option<String> {
    result.err().map(|fault| fault.to_string())
}

pub(crate) fn program(path: &std::path::Path) -> Program {
    Program { path: path.to_path_buf(), runtime: None, device: WorkerDevice::Auto }
}

pub(crate) fn package_folder(folder: &TempDir, package: &Package) -> PathBuf {
    folder.path().join(package.name().to_string())
}

#[test]
fn a_good_greeting_joins_and_encoding_splits_the_values_into_rows_and_dropping_shuts_the_link() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        for answer in [vec![0.5, 1.0, 1.5, 2.0, 2.5, 3.0], Vec::new()] {
            let Some(Message::Encode { call, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
            talk.say(&Message::Vectors { id: call.id, width: 3, values: answer })?;
        }
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    assert_eq!(worker.model(), &ready(&package));
    let rows = vec![vec![1, 5, 2], vec![1, 2]];
    assert_eq!(
        worker.encode(rows, Urgency::Within(Duration::from_secs(20)))?,
        [vec![0.5, 1.0, 1.5], vec![2.0, 2.5, 3.0]]
    );
    assert_eq!(worker.encode(Vec::new(), Urgency::Bulk)?, Vec::<Vec<f32>>::new());
    drop(worker);
    let seen = finished(server)?;
    let Some(Message::Hello { version, token }) = seen.first() else { return Err("a hello".into()) };
    assert_eq!((*version, token.as_str()), (VERSION, TOKEN));
    let asked: Vec<u64> = seen
        .iter()
        .filter_map(|message| {
            let Message::Encode { call, .. } = message else { return None };
            Some(call.id)
        })
        .collect();
    assert_eq!(asked, [1, 2]);
    assert_eq!(
        seen.last(),
        Some(&Message::Encode {
            call: sift_proto::message::Ticket { id: 2, urgent: false, budget_ms: 0 },
            rows: Vec::new(),
        })
    );
    Ok(())
}

#[test]
fn a_ready_for_another_model_is_refused_with_the_other_model_message() -> Tested {
    let (_folder, package) = opened(None)?;
    let other = Model { front: ContentHash::of(b"another model"), ..ready(&package) };
    let (address, server) = greeting_then(other, Talk::drain)?;
    assert_eq!(
        refusal(&address, &package)?,
        "the worker runs another model than this one: give both the same model folder"
    );
    finished(server)?;
    Ok(())
}

#[test]
fn a_failed_greeting_returns_its_reason() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = remote(|mut talk| {
        talk.hear()?;
        talk.say(&Message::Failed { id: 0, reason: "the token is wrong".to_owned() })?;
        Ok(talk.seen)
    })?;
    assert_eq!(refusal(&address, &package)?, "the token is wrong");
    finished(server)?;
    Ok(())
}

#[test]
fn a_connection_closed_after_the_greeting_or_an_answer_of_another_kind_is_an_error() -> Tested {
    let (_folder, package) = opened(None)?;
    let (first_address, first_server) = remote(|mut talk| {
        talk.hear()?;
        Ok(talk.seen)
    })?;
    assert_eq!(refusal(&first_address, &package)?, SILENT);
    finished(first_server)?;
    let (second_address, second_server) = remote(|mut talk| {
        talk.hear()?;
        talk.say(&Message::Bye)?;
        talk.drain()
    })?;
    assert_eq!(refusal(&second_address, &package)?, SILENT);
    finished(second_server)?;
    let (third_address, third_server) = remote(|mut talk| {
        talk.hear()?;
        talk.say(&Message::Vectors { id: 0, width: 1, values: vec![1.0] })?;
        talk.drain()
    })?;
    assert_eq!(refusal(&third_address, &package)?, SILENT);
    finished(third_server)?;
    Ok(())
}

#[test]
fn an_address_without_a_port_or_to_a_closed_port_names_the_address() -> Tested {
    let (_folder, package) = opened(None)?;
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.local_addr()?.to_string()
    };
    for address in ["127.0.0.1", "no port here", closed.as_str()] {
        let message = refusal(address, &package)?;
        assert!(message.contains(address) && message.contains("could not be reached"), "{message}");
    }
    Ok(())
}

#[test]
fn an_encode_answered_with_another_kind_or_a_wrong_count_is_an_error() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let wrong: [fn(u64) -> Message; 4] = [
            |id| Message::Scores { id, values: vec![1.0] },
            |id| Message::Vectors { id, width: 3, values: vec![1.0; 5] },
            |id| Message::Vectors { id, width: 0, values: Vec::new() },
            |id| Message::Vectors { id, width: 3, values: vec![1.0; 3] },
        ];
        for answer in wrong {
            let Some(Message::Encode { call, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
            talk.say(&answer(call.id))?;
        }
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let rows = vec![vec![1, 2], vec![1, 3]];
    for _ in 0..3 {
        let message = said(worker.encode(rows.clone(), Urgency::Bulk)).ok_or("an error")?;
        assert_eq!(message, "the model worker answered something else than vectors");
    }
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk)?, [vec![1.0, 1.0, 1.0]]);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn an_encode_after_the_worker_hung_up_says_it_ended_without_an_answer() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.hear()?;
        Ok(talk.seen)
    })?;
    let worker = joined(&address, &package)?;
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::from_secs(20)))).ok_or("an error")?;
    assert_eq!(message, SILENT);
    finished(server)?;
    Ok(())
}

#[test]
fn tokens_start_with_the_query_or_the_passage_prompt() -> Tested {
    let prompts = Some(("amber ", "basalt "));
    let (_folder, package) = opened(prompts)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = joined(&address, &package)?;
    let word = id("cedar").ok_or("a word")?;
    let (amber, basalt) = (id("amber").ok_or("a word")?, id("basalt").ok_or("a word")?);
    assert_eq!(worker.tokens("cedar", true)?, [1, amber, word, 2]);
    assert_eq!(worker.tokens("cedar", false)?, [1, basalt, word, 2]);
    drop(worker);
    finished(server)?;
    let (_plain, plain_package) = opened(None)?;
    let (plain_address, plain_server) = greeting_then(ready(&plain_package), Talk::drain)?;
    let plain_worker = joined(&plain_address, &plain_package)?;
    assert_eq!(plain_worker.tokens("cedar", true)?, [1, word, 2]);
    drop(plain_worker);
    finished(plain_server)?;
    Ok(())
}

#[test]
fn a_worker_program_that_does_not_exist_is_an_error_naming_it() -> Tested {
    let (root, package) = opened(None)?;
    let folder = package_folder(&root, &package);
    let path = PathBuf::from("definitely-not-a-program-sift");
    let message = Worker::start(&program(&path), &package, &folder, &patient()).err().ok_or("an error")?.to_string();
    assert!(message.contains("definitely-not-a-program-sift") && message.contains("could not be reached"), "{message}");
    let runtime = Program { path, runtime: Some(PathBuf::from("a-runtime-folder")), device: WorkerDevice::Gpu };
    let again = Worker::start(&runtime, &package, &folder, &patient()).err().ok_or("an error")?.to_string();
    assert!(again.contains("definitely-not-a-program-sift"), "{again}");
    Ok(())
}

#[test]
fn devices_are_read_and_written_by_their_names() {
    for (text, device) in [("auto", WorkerDevice::Auto), ("gpu", WorkerDevice::Gpu), ("cpu", WorkerDevice::Cpu)] {
        assert_eq!(
            (WorkerDevice::parse(text), device.written(), WorkerDevice::parse("other")),
            (Some(device), text, None)
        );
    }
}

#[test]
fn an_answer_that_is_no_message_is_refused_with_what_was_wrong() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = remote(|mut talk| {
        talk.hear()?;
        io::Write::write_all(&mut talk.stream, &[0xff; 16]).map_err(|error| error.to_string())?;
        talk.drain()
    })?;
    assert_eq!(refusal(&address, &package)?, "a message larger than 256 MiB was announced");
    finished(server)?;
    Ok(())
}

#[test]
fn a_program_that_is_no_worker_is_ended_and_the_start_says_so() -> Tested {
    let (root, package) = opened(None)?;
    let folder = package_folder(&root, &package);
    let path = std::env::current_exe()?;
    let message = Worker::start(&program(&path), &package, &folder, &patient()).err().ok_or("an error")?.to_string();
    assert_eq!(message, SILENT);
    Ok(())
}
