use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use sift_testkit::papers::{Papers, Subject, issued};
use sift_testkit::secure::secure_host;

type Tried<T> = Result<T, Box<dyn std::error::Error>>;

const BEFORE_2050: u64 = 2_000_000_000;
const AFTER_2050: u64 = 4_102_444_800;

fn papers_for(host: &str, ends: u64) -> Papers {
    issued(&Subject { seed: 200, host, begins: 0, ends })
}

fn trusting(papers: &Papers, host: &str, address: &str) -> Tried<StreamOwned<ClientConnection, TcpStream>> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(papers.certificate.as_bytes())?)?;
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let session = ClientConnection::new(Arc::new(config), ServerName::try_from(host.to_owned())?)?;
    Ok(StreamOwned::new(session, TcpStream::connect(address)?))
}

fn greeted(host: &str, ends: u64) -> Tried<Vec<u8>> {
    let papers = papers_for(host, ends);
    let server = secure_host(&papers, |asked| asked.as_bytes().to_vec())?;
    let mut secured = trusting(&papers, host, &server.address)?;
    secured.write_all(b"ping\r\n\r\n")?;
    let mut answered = Vec::new();
    secured.read_to_end(&mut answered)?;
    Ok(answered)
}

#[test]
fn a_certificate_for_an_address_that_ends_before_2050_is_accepted() -> Tried<()> {
    assert_eq!(greeted("127.0.0.1", BEFORE_2050)?, b"ping\r\n\r\n");
    Ok(())
}

#[test]
fn a_certificate_for_a_name_that_ends_after_2050_is_accepted() -> Tried<()> {
    assert_eq!(greeted("models.example.org", AFTER_2050)?, b"ping\r\n\r\n");
    Ok(())
}

#[test]
fn a_certificate_that_has_ended_is_refused() {
    let found = greeted("127.0.0.1", 86_400).map_err(|error| error.to_string());
    let cause = found.map_err(|error| error.split(": verification").next().map(str::to_owned));
    assert_eq!(cause, Err(Some("invalid peer certificate: certificate expired".to_owned())));
}

#[test]
fn papers_are_written_as_labelled_pem() {
    let papers = papers_for("example.org", AFTER_2050);
    let ends = |text: &str| [text.lines().next(), text.lines().last()].map(|line| line.map(str::to_owned));
    let labels = |label: &str| [format!("-----BEGIN {label}-----"), format!("-----END {label}-----")].map(Some);
    assert_eq!(ends(&papers.certificate), labels("CERTIFICATE"));
    assert_eq!(ends(&papers.key), labels("PRIVATE KEY"));
    let widest = papers.certificate.lines().skip(1).map(str::len).max();
    assert_eq!(widest, Some(64));
}

#[test]
fn papers_without_a_usable_key_start_no_host() {
    let papers = Papers { certificate: String::new(), key: String::new() };
    let found = secure_host(&papers, |_| Vec::new()).map(|_| ()).map_err(|error| error.kind());
    assert_eq!(found, Err(io::ErrorKind::Other));
}
