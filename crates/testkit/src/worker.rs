use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::{Encoder, Urgency};
use sift_proto::message::{Message, Model};
use sift_proto::stream::{receive, send};

use crate::encoder::Fake;

const IDLE: Duration = Duration::from_secs(20);

/// A remote model worker in a thread: it speaks the worker protocol and answers every encode call with the vectors
/// of a `Fake` encoder, as the model of the package whose `front` it was given. Dropping it stops it accepting.
pub struct Serving {
    pub address: String,
    stop: Arc<AtomicBool>,
}

impl Serving {
    /// The model it announces: that of the fake encoder, on the `cpu`, with the given front.
    pub fn start(front: ContentHash, token: &str, key: &str) -> io::Result<Self> {
        Self::with(front, token, Fake::new(key))
    }

    /// As `start`, with the given fake encoder, for one that is told to fail.
    pub fn with(front: ContentHash, token: &str, fake: Fake) -> io::Result<Self> {
        Self::listening(front, token, fake, None)
    }

    /// As `with`, but the first connection it accepts is closed once it has answered `calls` encode calls: the
    /// next encode call on it gets no answer, and later connections are answered without end.
    pub fn cutting(front: ContentHash, token: &str, fake: Fake, calls: usize) -> io::Result<Self> {
        Self::listening(front, token, fake, Some(calls))
    }

    /// As `with`, answering on a listener the caller holds already.
    pub fn on(listener: TcpListener, front: ContentHash, token: &str, fake: Fake) -> io::Result<Self> {
        Self::answering(listener, front, token, fake, None)
    }

    fn listening(front: ContentHash, token: &str, fake: Fake, cut: Option<usize>) -> io::Result<Self> {
        Self::answering(TcpListener::bind("127.0.0.1:0")?, front, token, fake, cut)
    }

    fn answering(
        listener: TcpListener,
        front: ContentHash,
        token: &str,
        fake: Fake,
        cut: Option<usize>,
    ) -> io::Result<Self> {
        let address = listener.local_addr()?.to_string();
        let fake = Arc::new(fake);
        let model = Model { front, device: "cpu".to_owned(), ..fake.model().clone() };
        let (stop, token) = (Arc::new(AtomicBool::new(false)), token.to_owned());
        let stopped = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut cut = cut;
            for stream in listener.incoming().flatten() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let (fake, model, token) = (Arc::clone(&fake), model.clone(), token.clone());
                let limit = cut.take();
                std::thread::spawn(move || talk(stream, &fake, &model, &token, limit).ok());
            }
        });
        Ok(Self { address, stop })
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        TcpStream::connect(&self.address).ok();
    }
}

fn talk(mut stream: TcpStream, fake: &Fake, model: &Model, token: &str, limit: Option<usize>) -> io::Result<()> {
    let mut answered = 0_usize;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(IDLE))?;
    while let Some(message) = receive(&mut stream)? {
        let answer = match message {
            Message::Hello { token: heard, .. } if heard == token => Message::Ready(model.clone()),
            Message::Hello { .. } => Message::Failed { id: 0, reason: "the worker token is wrong".to_owned() },
            Message::Encode { .. } if limit.is_some_and(|limit| answered >= limit) => return Ok(()),
            Message::Encode { call, rows } => {
                answered += 1;
                let urgency = if call.urgent { Urgency::Within(IDLE) } else { Urgency::Bulk };
                match fake.encode(rows, urgency) {
                    Ok(vectors) => Message::Vectors { id: call.id, width: model.width, values: vectors.concat() },
                    Err(reason) => Message::Failed { id: call.id, reason },
                }
            }
            Message::Bye => return Ok(()),
            _ => Message::Failed { id: 0, reason: "this worker only encodes".to_owned() },
        };
        send(&mut stream, &answer)?;
    }
    Ok(())
}
