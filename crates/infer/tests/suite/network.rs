use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_infer::loaded::Loaded;
use sift_infer::serve::{answering, listen};
use sift_model::formula::Purpose;
use sift_model::package::Package;
use sift_proto::message::{Message, Model, Ticket, Timing, VERSION};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::until;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::common::{WIDTH, apart, model, row};

use crate::Tested;

const TOKEN: &str = "s3cret";

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.0).extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Shared {
    fn text(&self) -> String {
        String::from_utf8_lossy(&locked(&self.0)).into_owned()
    }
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

fn connect(address: &str) -> Result<TcpStream, io::Error> {
    let stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    Ok(stream)
}

fn converse(address: &str, token: &str, rows: &[Vec<u32>]) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    let mut stream = connect(address)?;
    send(&mut stream, &Message::Hello { version: VERSION, token: token.to_owned() })?;
    let call = Ticket { id: 3, urgent: false, budget_ms: 0 };
    send(&mut stream, &Message::Encode { call, rows: rows.to_vec() })?;
    send(&mut stream, &Message::Bye)?;
    let mut found = Vec::new();
    while let Some(message) = receive(&mut stream)? {
        found.push(message);
    }
    Ok(found)
}

fn rejected(address: &str) -> Result<Vec<Message>, Box<dyn std::error::Error>> {
    let mut stream = connect(address)?;
    send(&mut stream, &Message::Hello { version: VERSION, token: "wrong".to_owned() })?;
    let mut found = Vec::new();
    while let Some(message) = receive(&mut stream)? {
        found.push(message);
    }
    Ok(found)
}

fn garbage(address: &str, bytes: &[u8]) -> Result<(), io::Error> {
    let mut stream = connect(address)?;
    stream.write_all(bytes)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut rest = Vec::new();
    match stream.read_to_end(&mut rest) {
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Ok(()),
        other => other.map(|_| ()),
    }
}

fn frame(message: &Message) -> Result<Vec<u8>, io::Error> {
    let mut wire = Vec::new();
    send(&mut wire, message)?;
    Ok(wire)
}

fn assert_answered(messages: &[Message], rows: &[Vec<u32>], loaded: &Loaded) -> Tested {
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(matches!(messages.first(), Some(Message::Ready(_))));
    let Some(Message::Vectors { id, width, values }) = messages.get(1) else { return Err("vectors".into()) };
    assert_eq!((*id, usize::try_from(*width)?, values.len()), (3, WIDTH, rows.len().saturating_mul(WIDTH)));
    assert!(apart(values, &loaded.embed(rows)?) < 1e-6);
    Ok(())
}

#[test]
fn callers_are_served_one_after_another_and_a_broken_caller_is_dropped_and_logged() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let rows = vec![row(&mut Seeded::new(5), 4)?];
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let log = Shared::default();
    let mut writing = log.clone();
    let hello = frame(&Message::Hello { version: VERSION, token: TOKEN.to_owned() })?;
    let mut damaged = hello.clone();
    if let Some(last) = damaged.last_mut() {
        *last ^= 0x01;
    }
    let oversize = [u64::MAX.to_le_bytes().as_slice(), &[0; 8]].concat();
    let cut = hello.get(..20).ok_or("a prefix")?.to_vec();
    let outcome = std::thread::scope(|scope| {
        let server = scope
            .spawn(|| answering(&loaded, &described(&package), TOKEN, &mut listener.incoming().take(6), &mut writing));
        let clients = || -> Tested {
            assert_answered(&converse(&address, TOKEN, &rows)?, &rows, &loaded)?;
            garbage(&address, &oversize)?;
            garbage(&address, &damaged)?;
            let refused = rejected(&address)?;
            assert!(matches!(refused.as_slice(), [Message::Failed { id: 0, .. }]), "{refused:?}");
            garbage(&address, &cut)?;
            assert_answered(&converse(&address, TOKEN, &rows)?, &rows, &loaded)
        };
        let outcome = clients();
        until(|| TcpStream::connect(&address).is_err() || server.is_finished());
        (outcome, server.join())
    });
    let (clients, served) = outcome;
    clients?;
    served.map_err(|_panicked| "the server thread panicked")??;
    let dropped = log.text().lines().filter(|line| line.starts_with("sift-model: a caller was dropped: ")).count();
    assert_eq!(dropped, 3, "{}", log.text());
    Ok(())
}

#[test]
fn a_caller_that_could_not_be_taken_is_logged_and_the_next_is_served() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let rows = vec![row(&mut Seeded::new(7), 3)?];
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let log = Shared::default();
    let mut writing = log.clone();
    let outcome = std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut callers =
                std::iter::once(Err(io::Error::other("no handle left"))).chain(listener.incoming().take(1));
            answering(&loaded, &described(&package), TOKEN, &mut callers, &mut writing)
        });
        let client = converse(&address, TOKEN, &rows);
        (client, server.join())
    });
    let (client, served) = outcome;
    assert_answered(&client?, &rows, &loaded)?;
    served.map_err(|_panicked| "the server thread panicked")??;
    assert!(log.text().contains("sift-model: a caller could not be taken: no handle left"), "{}", log.text());
    Ok(())
}

#[test]
fn listening_is_refused_without_a_token() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let log = Shared::default();
    let refused = listen(&loaded, &described(&package), "", "127.0.0.1:0", &mut log.clone());
    let error = refused.err().ok_or("a refusal")?;
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("give --token"), "{error}");
    assert_eq!(log.text(), "");
    Ok(())
}

#[test]
fn an_address_that_cannot_be_bound_is_an_error() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let taken = TcpListener::bind("127.0.0.1:0")?;
    let in_use = taken.local_addr()?.to_string();
    for address in ["not an address", "127.0.0.1:99999", in_use.as_str(), ""] {
        let log = Shared::default();
        let refused = listen(&loaded, &described(&package), TOKEN, address, &mut log.clone());
        let error = refused.err().ok_or("a refusal")?;
        assert_ne!(error.to_string(), "", "{address:?}");
        assert_eq!(log.text(), "", "{address:?}");
    }
    Ok(())
}

#[test]
fn a_slow_greeting_does_not_hold_the_worker_listener() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    let rows = vec![row(&mut Seeded::new(18), 3)?];
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let mut writing = Shared::default();
    let outcome: Tested = std::thread::scope(|scope| {
        let server = scope
            .spawn(|| answering(&loaded, &described(&package), TOKEN, &mut listener.incoming().take(2), &mut writing));
        let slow = TcpStream::connect(&address)?;
        let messages = converse(&address, TOKEN, &rows)?;
        slow.shutdown(std::net::Shutdown::Both)?;
        let outcome = assert_answered(&messages, &rows, &loaded);
        let done = server.join().map_err(|_panicked| "the server thread panicked")?;
        done?;
        outcome
    });
    outcome?;
    Ok(())
}

#[test]
fn a_listening_worker_answers_a_caller_on_the_address_it_announces() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::ModernBert, Pooled::Mean)?;
    let rows = vec![row(&mut Seeded::new(6), 3)?, row(&mut Seeded::new(7), 3)?];
    let log = Shared::default();
    let (writing, model) = (log.clone(), described(&package));
    let direct = loaded.embed(&rows)?;
    let checker = Arc::new(loaded);
    let serving = Arc::clone(&checker);
    std::thread::spawn(move || listen(&serving, &model, TOKEN, "127.0.0.1:0", &mut writing.clone()));
    until(|| log.text().contains(" with cpu"));
    let text = log.text();
    let address = text
        .split("answering on ")
        .nth(1)
        .and_then(|rest| rest.split(" with").next())
        .ok_or("the announced address")?
        .to_owned();
    let messages = converse(&address, TOKEN, &rows)?;
    assert_answered(&messages, &rows, &checker)?;
    let Some(Message::Vectors { values, .. }) = messages.get(1) else { return Err("vectors".into()) };
    assert!(apart(values, &direct) < 1e-6);
    Ok(())
}
