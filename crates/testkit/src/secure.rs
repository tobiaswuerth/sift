use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::listen::Acceptor;
use crate::papers::Papers;

const ASKED_END: &[u8] = b"\r\n\r\n";
const MOST_ASKED: usize = 64 << 10;
const REST_PATIENCE: Duration = Duration::from_secs(5);

fn presented(papers: &Papers) -> io::Result<Arc<ServerConfig>> {
    let chain: Result<Vec<CertificateDer<'static>>, _> =
        CertificateDer::pem_slice_iter(papers.certificate.as_bytes()).collect();
    let key = PrivateKeyDer::from_pem_slice(papers.key.as_bytes()).map_err(io::Error::other)?;
    let building = ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?;
    let config = building.with_no_client_auth().with_single_cert(chain.map_err(io::Error::other)?, key);
    config.map(Arc::new).map_err(io::Error::other)
}

fn head(from: &mut impl Read) -> io::Result<String> {
    let mut heard = Vec::new();
    let mut byte = [0_u8; 1];
    while !heard.ends_with(ASKED_END) && heard.len() < MOST_ASKED {
        if from.read(&mut byte)? == 0 {
            break;
        }
        heard.extend_from_slice(&byte);
    }
    Ok(String::from_utf8_lossy(&heard).into_owned())
}

fn answer(config: &Arc<ServerConfig>, stream: TcpStream, reply: &dyn Fn(&str) -> Vec<u8>) -> io::Result<()> {
    let session = ServerConnection::new(Arc::clone(config)).map_err(io::Error::other)?;
    let mut secured = StreamOwned::new(session, stream);
    let asked = head(&mut secured)?;
    secured.write_all(&reply(&asked))?;
    secured.conn.send_close_notify();
    secured.flush()?;
    hear_out(&mut secured.sock)
}

fn hear_out(stream: &mut TcpStream) -> io::Result<()> {
    stream.shutdown(Shutdown::Write)?;
    stream.set_read_timeout(Some(REST_PATIENCE))?;
    io::copy(stream, &mut io::sink()).map(|_| ())
}

pub fn secure_host(papers: &Papers, reply: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> io::Result<Acceptor> {
    let config = presented(papers)?;
    Acceptor::start(move |stream| {
        answer(&config, stream, &reply).unwrap_or_default();
    })
}
