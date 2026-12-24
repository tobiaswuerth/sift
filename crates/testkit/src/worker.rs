use std::io;
use std::net::{TcpListener, TcpStream};
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::{Encoder, Running, Urgency};
use sift_proto::message::{Message, Model, ModelWork, Ticket, Timing};
use sift_proto::stream::{receive, send};

use crate::encoder::Fake;
use crate::listen::Acceptor;
use crate::ranker::RANKED_ROWS;
use crate::vouched::received;

const FAKE_IDLE: Duration = Duration::from_secs(20);

pub struct Serving {
    acceptor: Acceptor,
    fake: Option<Arc<Fake>>,
    asked: Arc<Mutex<Vec<u64>>>,
}

impl Deref for Serving {
    type Target = Acceptor;

    fn deref(&self) -> &Acceptor {
        &self.acceptor
    }
}

impl Serving {
    pub fn resume(&self) {
        self.fake.iter().for_each(|fake| fake.resume());
    }

    #[must_use]
    pub fn asked(&self) -> Vec<u64> {
        locked(&self.asked).clone()
    }

    pub fn start(front: ContentHash, token: &str, key: &str) -> io::Result<Self> {
        Self::with(front, token, Fake::new(key))
    }

    pub fn with(front: ContentHash, token: &str, fake: Fake) -> io::Result<Self> {
        Self::listening(front, token, fake, None)
    }

    pub fn cutting(front: ContentHash, token: &str, fake: Fake, calls: usize) -> io::Result<Self> {
        Self::listening(front, token, fake, Some(calls))
    }

    pub fn on(listener: TcpListener, front: ContentHash, token: &str, fake: Fake) -> io::Result<Self> {
        Self::answering(listener, front, token, fake, None)
    }

    fn listening(front: ContentHash, token: &str, fake: Fake, cut: Option<usize>) -> io::Result<Self> {
        Self::answering(TcpListener::bind("127.0.0.1:0")?, front, token, fake, cut)
    }

    pub fn ranking(front: ContentHash, token: &str, key: &str) -> io::Result<Self> {
        let model = Model {
            front,
            weights: ContentHash::of(key.as_bytes()),
            width: 0,
            most_tokens: 4096,
            most_rows: RANKED_ROWS,
            work: ModelWork::Ranks,
            device: "cpu".to_owned(),
            timing: Timing::default(),
        };
        Self::bound(TcpListener::bind("127.0.0.1:0")?, model, None, token, None)
    }

    fn answering(
        listener: TcpListener,
        front: ContentHash,
        token: &str,
        fake: Fake,
        cut: Option<usize>,
    ) -> io::Result<Self> {
        let model = Model { front, device: "cpu".to_owned(), ..fake.model().clone() };
        Self::bound(listener, model, Some(fake), token, cut)
    }

    fn bound(
        listener: TcpListener,
        model: Model,
        fake: Option<Fake>,
        token: &str,
        cut: Option<usize>,
    ) -> io::Result<Self> {
        let (fake, token, cut) = (fake.map(Arc::new), token.to_owned(), Mutex::new(cut));
        let asked: Arc<Mutex<Vec<u64>>> = Arc::new(Mutex::new(Vec::new()));
        let kept = fake.clone();
        let recorded = Arc::clone(&asked);
        let listening = Acceptor::on(listener, move |stream| {
            let limit = locked(&cut).take();
            let worker =
                Responder { fake: fake.as_deref(), model: &model, token: &token, limit, answered: 0, asked: &recorded };
            talk(stream, worker).ok();
        })?;
        Ok(Self { acceptor: listening, fake: kept, asked })
    }
}

struct Responder<'a> {
    fake: Option<&'a Fake>,
    model: &'a Model,
    token: &'a str,
    limit: Option<usize>,
    answered: usize,
    asked: &'a Mutex<Vec<u64>>,
}

impl Responder<'_> {
    fn reply(&mut self, message: Message) -> Option<Message> {
        match message {
            Message::Hello { token, .. } if token == self.token => Some(Message::Ready(self.model.clone())),
            Message::Hello { .. } => Some(refusal("the worker token is wrong")),
            Message::Encode { call, rows } => {
                locked(self.asked).push(call.id);
                self.encoded(call, rows)
            }
            Message::Rank { call, pairs } => {
                locked(self.asked).push(call.id);
                Some(self.ranked(call, &pairs))
            }
            Message::Bye => None,
            Message::Ready(_)
            | Message::Vectors { .. }
            | Message::Scores { .. }
            | Message::Failed { .. }
            | Message::Refused { .. }
            | Message::Convert { .. }
            | Message::Reading { .. }
            | Message::Part { .. }
            | Message::Readouts { .. }
            | Message::Draw { .. }
            | Message::Drawn { .. }
            | Message::Undrawn { .. }
            | Message::Page(_) => Some(refusal("this worker only encodes")),
        }
    }

    fn ranked(&self, call: Ticket, pairs: &[Vec<u32>]) -> Message {
        if self.fake.is_some() {
            return refusal("this worker only encodes");
        }
        let long = |pair: &Vec<u32>| f32::from(u16::try_from(pair.len()).unwrap_or(u16::MAX));
        Message::Scores { id: call.id, values: pairs.iter().map(long).collect() }
    }

    fn encoded(&mut self, call: Ticket, rows: Vec<Vec<u32>>) -> Option<Message> {
        if self.limit.is_some_and(|limit| self.answered >= limit) {
            return None;
        }
        self.answered = self.answered.saturating_add(1);
        let urgency = if call.urgent { Urgency::Within(FAKE_IDLE) } else { Urgency::Bulk };
        let Some(fake) = self.fake else { return Some(refusal("this worker only ranks")) };
        Some(match fake.encode(rows, urgency) {
            Ok(vectors) => Message::Vectors { id: call.id, width: self.model.width, values: vectors.concat() },
            Err(fault) => Message::Failed { id: call.id, reason: fault.to_string() },
        })
    }
}

fn refusal(reason: &str) -> Message {
    Message::Failed { id: 0, reason: reason.to_owned() }
}

fn talk(stream: TcpStream, mut worker: Responder<'_>) -> io::Result<()> {
    let mut link = received(stream)?;
    link.settle(Some(FAKE_IDLE), None)?;
    while let Some(message) = receive(&mut link)? {
        let Some(answer) = worker.reply(message) else { return Ok(()) };
        send(&mut link, &answer)?;
    }
    Ok(())
}
