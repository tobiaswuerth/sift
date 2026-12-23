use std::io;
use std::time::Duration;

use sift_tls::identity::Presented;
use tokio::net::TcpStream;
use tokio_rustls::{TlsAcceptor, server};

pub(crate) const GREETING: Duration = Duration::from_secs(5);
const HANDSHAKE_RECORD: u8 = 0x16;

pub(crate) enum Welcomed {
    Secured(Box<server::TlsStream<TcpStream>>),
    Plain(TcpStream),
    Gone,
}

async fn met(stream: TcpStream, presented: &Presented) -> io::Result<Welcomed> {
    let mut first = [0_u8; 1];
    if stream.peek(&mut first).await? == 0 {
        return Ok(Welcomed::Gone);
    }
    if first != [HANDSHAKE_RECORD] {
        return Ok(Welcomed::Plain(stream));
    }
    let secured = TlsAcceptor::from(presented.config()).accept(stream).await?;
    Ok(Welcomed::Secured(Box::new(secured)))
}

pub(crate) async fn welcomed(stream: TcpStream, presented: &Presented, greeting: Duration) -> io::Result<Welcomed> {
    tokio::time::timeout(greeting, met(stream, presented)).await?
}
