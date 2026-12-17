use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use sift_proto::message::{Message, Model, VERSION};
use sift_proto::stream::{receive, send};

use crate::loaded::Loaded;

const IDLE: Duration = Duration::from_mins(15);
const REFUSED: &str = "the greeting names another protocol version or a wrong token: use the same sift on both ends";

pub fn served(
    model: &Loaded,
    described: &Model,
    token: &str,
    from: &mut dyn Read,
    to: &mut dyn Write,
) -> io::Result<()> {
    let greeted = receive(from)?;
    let welcome =
        matches!(&greeted, Some(Message::Hello { version, token: given }) if *version == VERSION && given == token);
    if !welcome {
        return send(to, &Message::Failed { id: 0, reason: REFUSED.to_owned() });
    }
    send(to, &Message::Ready(described.clone()))?;
    while let Some(message) = receive(from)? {
        let answer = match message {
            Message::Encode { call, rows } => {
                let width = described.width;
                answered(call.id, model.embed(&rows).map(|values| Message::Vectors { id: call.id, width, values }))
            }
            Message::Rank { call, pairs } => {
                answered(call.id, model.score(&pairs).map(|values| Message::Scores { id: call.id, values }))
            }
            Message::Bye => return Ok(()),
            _ => Message::Failed { id: 0, reason: "only encode and rank are answered".to_owned() },
        };
        send(to, &answer)?;
    }
    Ok(())
}

fn answered(id: u64, result: candle_core::Result<Message>) -> Message {
    result.unwrap_or_else(|error| Message::Failed { id, reason: error.to_string() })
}

pub fn answering(
    model: &Loaded,
    described: &Model,
    token: &str,
    callers: impl Iterator<Item = io::Result<TcpStream>>,
    log: &mut dyn Write,
) -> io::Result<()> {
    for caller in callers {
        let mut writing = caller?;
        writing.set_read_timeout(Some(IDLE))?;
        writing.set_nodelay(true)?;
        let mut reading = writing.try_clone()?;
        if let Err(error) = served(model, described, token, &mut reading, &mut writing) {
            writeln!(log, "sift-model: a caller was dropped: {error}").ok();
        }
    }
    Ok(())
}

pub fn listened(model: &Loaded, described: &Model, token: &str, address: &str, log: &mut dyn Write) -> io::Result<()> {
    if token.is_empty() {
        let reason = "other machines are answered only with a token: give --token";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    }
    let listener = TcpListener::bind(address)?;
    writeln!(log, "sift-model: answering on {} with {}", listener.local_addr()?, described.device).ok();
    answering(model, described, token, listener.incoming(), log)
}
