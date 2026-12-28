use std::io;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_tls::duplex::TlsLink;
use sift_tls::identity::{Presented, Sourced};
use sift_tls::link::{Hurry, Link};
use sift_tls::trust::Trusted;

use crate::clock::Still;
use crate::papers::{Papers, Subject, issued};

const SEED: u8 = 41;
const VOUCHED_UNTIL: u64 = 4_000_000_000;
const CERTIFICATE_FILE: &str = "worker.pem";
const KEY_FILE: &str = "worker.key";
const GREETED_WITHIN: Duration = Duration::from_secs(20);

#[must_use]
pub fn worker_papers() -> Papers {
    issued(&Subject { seed: SEED, host: "127.0.0.1", begins: 0, ends: VOUCHED_UNTIL })
}

pub fn presented() -> io::Result<Presented> {
    let Papers { certificate, key } = worker_papers();
    let shown = Sourced { file: Path::new(CERTIFICATE_FILE), bytes: certificate.as_bytes() };
    let proof = Sourced { file: Path::new(KEY_FILE), bytes: key.as_bytes() };
    Presented::read(&shown, &proof).map_err(io::Error::other)
}

pub fn trusted() -> io::Result<Trusted> {
    let certificate = worker_papers().certificate;
    Trusted::read(certificate.as_bytes(), Path::new(CERTIFICATE_FILE)).map_err(io::Error::other)
}

pub struct PaperFiles {
    pub certificate: PathBuf,
    pub key: PathBuf,
}

fn lay(file: &Path, paper: &str) -> io::Result<()> {
    let lies = std::fs::read(file).is_ok_and(|held| held == paper.as_bytes());
    if lies { Ok(()) } else { std::fs::write(file, paper) }
}

pub fn papers_in(folder: &Path) -> io::Result<PaperFiles> {
    let Papers { certificate, key } = worker_papers();
    let files = PaperFiles { certificate: folder.join(CERTIFICATE_FILE), key: folder.join(KEY_FILE) };
    lay(&files.certificate, &certificate)?;
    lay(&files.key, &key)?;
    Ok(files)
}

fn hurry() -> Hurry {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), GREETED_WITHIN);
    Hurry { clock, deadline }
}

pub fn received(stream: TcpStream) -> io::Result<TlsLink> {
    stream.set_nodelay(true)?;
    TlsLink::received(stream, &presented()?, hurry()).map_err(io::Error::other)
}

pub fn hang_up_on(listener: TcpListener, callers: usize) {
    let hanging = move || listener.incoming().take(callers).for_each(drop);
    drop(std::thread::spawn(hanging));
}

pub fn joined(address: &str) -> io::Result<TlsLink> {
    let stream = TcpStream::connect(address)?;
    stream.set_nodelay(true)?;
    let link = TlsLink::joined(stream, &trusted()?, address, hurry()).map_err(io::Error::other)?;
    link.settle(Some(GREETED_WITHIN), Some(GREETED_WITHIN))?;
    Ok(link)
}
