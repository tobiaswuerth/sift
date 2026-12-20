mod link;
mod roles;

use std::fs;
use std::io;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_encode::worker::{Program, Worker};
use sift_encode::{Encoder, Running, Urgency, WorkerFault};
use sift_model::published::Published;
use sift_proto::message::{Message, Model, VERSION};
use sift_proto::stream::{receive, send};
use sift_store::disk::{Disk, SystemClock};
use sift_testkit::tiny::{Pooled, TinyModel, id, write};
use tempfile::TempDir;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Seen = Result<Vec<Message>, String>;

pub(crate) const TOKEN: &str = "s3cret";
pub(crate) const PATIENCE: Duration = Duration::from_secs(20);
pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";

pub(crate) struct Talk {
    pub(crate) stream: TcpStream,
    seen: Vec<Message>,
}

impl Talk {
    pub(crate) fn hear(&mut self) -> Result<Option<Message>, String> {
        let heard = receive(&mut self.stream).map_err(|error| error.to_string())?;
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

pub(crate) fn opened(prompts: Option<&str>) -> Result<(TempDir, Published), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Qwen3, Pooled::Last)?;
    if let Some(prompts) = prompts {
        fs::write(folder.path().join("config_sentence_transformers.json"), prompts)?;
    }
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let opened = Published::open(&Disk::new(clock), folder.path(), deadline)?;
    Ok((folder, opened))
}

pub(crate) fn ready(package: &Published) -> Model {
    Model {
        front: package.front,
        weights: ContentHash::of(b"weights"),
        width: 3,
        most_tokens: package.recipe.most_tokens,
        ranks: false,
        device: "cpu".to_owned(),
    }
}

pub(crate) fn remote(
    script: impl FnOnce(Talk) -> Seen + Send + 'static,
) -> Result<(String, JoinHandle<Seen>), io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().map_err(|error| error.to_string())?;
        stream.set_read_timeout(Some(PATIENCE)).map_err(|error| error.to_string())?;
        script(Talk { stream, seen: Vec::new() })
    });
    Ok((address, server))
}

pub(crate) fn greeting_then(
    model: Model,
    rest: impl FnOnce(Talk) -> Seen + Send + 'static,
) -> Result<(String, JoinHandle<Seen>), io::Error> {
    remote(move |mut talk| {
        talk.hear()?;
        talk.say(&Message::Ready(model))?;
        rest(talk)
    })
}

pub(crate) fn finished(server: JoinHandle<Seen>) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    Ok(server.join().map_err(|_panicked| "the fake worker panicked")??)
}

pub(crate) fn joined(address: &str, package: &Published) -> Result<Worker, String> {
    Worker::joined(address, TOKEN, package, PATIENCE).map_err(|fault| fault.to_string())
}

pub(crate) fn refusal(address: &str, package: &Published) -> Result<String, Box<dyn std::error::Error>> {
    Ok(joined(address, package).err().ok_or("the worker was accepted")?)
}

pub(crate) fn said<T>(result: Result<T, WorkerFault>) -> Option<String> {
    result.err().map(|fault| fault.to_string())
}

pub(crate) fn program(path: &std::path::Path) -> Program {
    Program { path: path.to_path_buf(), libraries: None }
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
fn an_encode_answered_with_a_failure_another_kind_or_a_wrong_count_is_an_error() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let wrong: [fn(u64) -> Message; 5] = [
            |id| Message::Failed { id, reason: "out of memory".to_owned() },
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
    assert_eq!(said(worker.encode(rows.clone(), Urgency::Bulk)).as_deref(), Some("out of memory"));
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
    let prompts = "{\"prompts\": {\"query\": \"amber \", \"document\": \"basalt \"}}";
    let (_folder, package) = opened(Some(prompts))?;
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
    let (_folder, package) = opened(None)?;
    let path = PathBuf::from("definitely-not-a-program-sift");
    let message = Worker::start(&program(&path), &package, PATIENCE).err().ok_or("an error")?.to_string();
    assert!(message.contains("definitely-not-a-program-sift") && message.contains("could not be reached"), "{message}");
    let libraries = Program { path, libraries: Some(std::ffi::OsString::from("a-library-folder")) };
    let again = Worker::start(&libraries, &package, PATIENCE).err().ok_or("an error")?.to_string();
    assert!(again.contains("definitely-not-a-program-sift"), "{again}");
    Ok(())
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
fn a_damaged_tokenizer_is_refused_when_the_worker_is_greeted() -> Tested {
    let (_folder, mut package) = opened(None)?;
    package.tokenizer = b"not a tokenizer".to_vec();
    let (address, server) = remote(|talk| Ok(talk.seen))?;
    let message = Worker::joined(&address, TOKEN, &package, PATIENCE).err().ok_or("an error")?.to_string();
    assert!(message.starts_with("the model's tokenizer.json cannot be used: "), "{message}");
    finished(server)?;
    Ok(())
}

#[test]
fn a_program_that_is_no_worker_is_ended_and_the_start_says_so() -> Tested {
    let (_folder, package) = opened(None)?;
    let path = std::env::current_exe()?;
    let message = Worker::start(&program(&path), &package, PATIENCE).err().ok_or("an error")?.to_string();
    assert_eq!(message, SILENT);
    Ok(())
}
