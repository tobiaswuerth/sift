use std::io;
use std::sync::Mutex;
use std::time::Duration;

use sift_core::held::locked;
use sift_tls::identity::Presented;
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::{Trusted, broken, named};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::{TlsAcceptor, TlsConnector, server};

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

pub(crate) async fn welcomed(stream: TcpStream, presented: &Presented) -> io::Result<Welcomed> {
    tokio::time::timeout(GREETING, met(stream, presented)).await?
}

pub(crate) async fn joined(
    stream: TcpStream,
    trusted: &Trusted,
    address: &str,
) -> Result<impl AsyncRead + AsyncWrite + Unpin + Send + use<>, Mistrust> {
    let host = named(address)?;
    let greeted = TlsConnector::from(trusted.config()).connect(host, stream).await;
    greeted.map_err(|error| broken(&error))
}

#[derive(Default)]
pub(crate) struct Roots {
    held: Mutex<Option<Trusted>>,
}

impl Roots {
    pub(crate) fn trusted(&self) -> Result<Trusted, Mistrust> {
        let mut held = locked(&self.held);
        if let Some(trusted) = held.as_ref() {
            return Ok(trusted.clone());
        }
        let fresh = Trusted::platform()?;
        *held = Some(fresh.clone());
        Ok(fresh)
    }
}
