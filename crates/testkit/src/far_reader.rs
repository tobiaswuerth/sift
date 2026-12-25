use std::io::{self, Cursor, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use sift_proto::message::Message;
use sift_proto::stream::{receive, send};
use sift_tls::duplex::TlsLink;

use crate::listen::Acceptor;
use crate::reader::{ReaderFake, attend_caller};
use crate::vouched::received;

const FAR_IDLE: Duration = Duration::from_secs(20);
pub const WRONG_TOKEN: &str = "the fake reader was given a wrong token";

struct CutLink(TlsLink);

impl Write for CutLink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Drop for CutLink {
    fn drop(&mut self) {
        self.0.cut();
    }
}

fn answer(stream: TcpStream, fake: &ReaderFake, token: &str) -> io::Result<()> {
    let mut link = received(stream)?;
    link.settle(Some(FAR_IDLE), None)?;
    let Some(hello) = receive(&mut link)? else { return Ok(()) };
    if !matches!(&hello, Message::Hello { token: given, .. } if given == token) {
        return send(&mut link, &Message::Failed { id: 0, reason: WRONG_TOKEN.to_owned() });
    }
    let mut greeted = Vec::new();
    send(&mut greeted, &hello)?;
    attend_caller(fake, Box::new(CutLink(link.clone())), Cursor::new(greeted).chain(link));
    Ok(())
}

pub fn listening(fake: &Arc<ReaderFake>, token: &'static str) -> io::Result<Acceptor> {
    let fake = Arc::clone(fake);
    Acceptor::start(move |stream| {
        answer(stream, &fake, token).ok();
    })
}
