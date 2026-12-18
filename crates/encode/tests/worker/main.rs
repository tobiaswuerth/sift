use std::fs;
use std::io;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_encode::worker::Worker;
use sift_encode::{Encoder, Urgency};
use sift_model::package::Package;
use sift_proto::message::{Message, Model, VERSION};
use sift_proto::stream::{receive, send};
use sift_store::disk::{Disk, SystemClock};
use sift_testkit::tiny::{Kind, Pooled, id, write};
use tempfile::TempDir;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Seen = Result<Vec<Message>, String>;

const TOKEN: &str = "s3cret";

struct Talk {
    stream: TcpStream,
    seen: Vec<Message>,
}

impl Talk {
    fn hear(&mut self) -> Result<Option<Message>, String> {
        let heard = receive(&mut self.stream).map_err(|error| error.to_string())?;
        self.seen.extend(heard.clone());
        Ok(heard)
    }

    fn say(&mut self, message: &Message) -> Result<(), String> {
        send(&mut self.stream, message).map_err(|error| error.to_string())
    }

    fn drain(mut self) -> Seen {
        while self.hear()?.is_some() {}
        Ok(self.seen)
    }
}

fn opened(prompts: Option<&str>) -> Result<(TempDir, Package), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), Kind::Qwen3, Pooled::Last)?;
    if let Some(prompts) = prompts {
        fs::write(folder.path().join("config_sentence_transformers.json"), prompts)?;
    }
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let opened = Package::open(&Disk::new(clock), folder.path(), deadline)?;
    Ok((folder, opened))
}

fn ready(package: &Package) -> Model {
    Model {
        front: package.front,
        weights: ContentHash::of(b"weights"),
        width: 3,
        most_tokens: package.recipe.most_tokens,
        ranks: false,
        device: "cpu".to_owned(),
    }
}

fn remote(script: impl FnOnce(Talk) -> Seen + Send + 'static) -> Result<(String, JoinHandle<Seen>), io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().map_err(|error| error.to_string())?;
        stream.set_read_timeout(Some(Duration::from_secs(20))).map_err(|error| error.to_string())?;
        script(Talk { stream, seen: Vec::new() })
    });
    Ok((address, server))
}

fn greeting_then(
    model: Model,
    rest: impl FnOnce(Talk) -> Seen + Send + 'static,
) -> Result<(String, JoinHandle<Seen>), io::Error> {
    remote(move |mut talk| {
        talk.hear()?;
        talk.say(&Message::Ready(model))?;
        rest(talk)
    })
}

fn finished(server: JoinHandle<Seen>) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    Ok(server.join().map_err(|_| "the fake worker panicked")??)
}

const PATIENCE: Duration = Duration::from_secs(20);

fn joined(address: &str, package: &Package) -> Result<Worker, String> {
    Worker::joined(address, TOKEN, package, PATIENCE)
}

fn refusal(address: &str, package: &Package) -> Result<String, Box<dyn std::error::Error>> {
    Ok(joined(address, package).err().ok_or("the worker was accepted")?)
}

mod link;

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
        worker.encode(rows.clone(), Urgency::Within(Duration::from_secs(20)))?,
        [vec![0.5, 1.0, 1.5], vec![2.0, 2.5, 3.0]]
    );
    assert_eq!(worker.encode(Vec::new(), Urgency::Bulk)?, Vec::<Vec<f32>>::new());
    drop(worker);
    let seen = finished(server)?;
    let Some(Message::Hello { version, token }) = seen.first() else { return Err("a hello".into()) };
    assert_eq!((*version, token.as_str()), (VERSION, TOKEN));
    let asked: Vec<(u64, bool, usize)> = seen
        .iter()
        .filter_map(|message| match message {
            Message::Encode { call, rows } => Some((call.id, call.urgent, rows.len())),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [(1, true, 2), (2, false, 0)]);
    assert!(matches!(seen.last(), Some(Message::Encode { .. })), "a remote link is shut, not told bye: {seen:?}");
    Ok(())
}

#[test]
fn a_ready_for_another_model_is_refused_with_the_other_model_message() -> Tested {
    let (_folder, package) = opened(None)?;
    let other = Model { front: ContentHash::of(b"another model"), ..ready(&package) };
    let (address, server) = greeting_then(other, Talk::drain)?;
    let message = refusal(&address, &package)?;
    assert!(message.contains("another model than this one"), "{message}");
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
    let (address, server) = remote(|mut talk| {
        talk.hear()?;
        Ok(talk.seen)
    })?;
    let message = refusal(&address, &package)?;
    assert!(message.contains("ended without an answer"), "{message}");
    finished(server)?;
    let (address, server) = remote(|mut talk| {
        talk.hear()?;
        talk.say(&Message::Bye)?;
        talk.drain()
    })?;
    assert!(refusal(&address, &package)?.contains("ended without an answer"));
    finished(server)?;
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
    assert_eq!(worker.encode(rows.clone(), Urgency::Bulk).err().as_deref(), Some("out of memory"));
    for _ in 0..3 {
        let message = worker.encode(rows.clone(), Urgency::Bulk).err().ok_or("an error")?;
        assert_eq!(message, "the model worker answered something else than vectors");
    }
    assert!(worker.encode(vec![vec![1, 2]], Urgency::Bulk).is_ok());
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
    let message = worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::from_secs(20))).err().ok_or("an error")?;
    assert!(message.contains("ended without an answer"), "{message}");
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
    let (_plain, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = joined(&address, &package)?;
    assert_eq!(worker.tokens("cedar", true)?, [1, word, 2]);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_worker_program_that_does_not_exist_is_an_error_naming_it() -> Tested {
    let (_folder, package) = opened(None)?;
    let program = Path::new("definitely-not-a-program-sift");
    let message = Worker::start(program, &package, PATIENCE).err().ok_or("an error")?;
    assert!(message.contains("definitely-not-a-program-sift") && message.contains("could not be reached"), "{message}");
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
fn a_program_that_is_no_worker_is_ended_and_the_start_says_so() -> Tested {
    let (_folder, package) = opened(None)?;
    // The test program itself is no worker: it refuses the arguments a worker takes and says nothing a worker would.
    let program = std::env::current_exe()?;
    let message = Worker::start(&program, &package, PATIENCE).err().ok_or("an error")?;
    assert_eq!(message, "the model worker ended without an answer: run it by hand to see why");
    Ok(())
}
