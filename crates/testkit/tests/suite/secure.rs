use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use sift_testkit::papers::{Subject, issued};
use sift_testkit::secure::secure_host;

type Tried<T> = Result<T, Box<dyn std::error::Error>>;

fn heard_of(said: &[u8]) -> Tried<usize> {
    let papers = issued(&Subject { seed: 9, host: "127.0.0.1", begins: 0, ends: 4_102_444_800 });
    let server = secure_host(&papers, |asked| asked.len().to_string().into_bytes())?;
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(papers.certificate.as_bytes())?)?;
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let session = ClientConnection::new(Arc::new(config), ServerName::try_from("127.0.0.1")?)?;
    let mut secured = StreamOwned::new(session, TcpStream::connect(&server.address)?);
    secured.write_all(said)?;
    secured.conn.send_close_notify();
    secured.flush()?;
    let mut answered = String::new();
    secured.read_to_string(&mut answered)?;
    Ok(answered.parse()?)
}

#[test]
fn a_request_that_ends_without_a_blank_line_is_heard_as_far_as_it_goes() -> Tried<()> {
    assert_eq!(heard_of(b"GET")?, 3);
    Ok(())
}

#[test]
fn a_request_without_an_end_is_heard_up_to_its_bound() -> Tried<()> {
    assert_eq!(heard_of(&vec![b'a'; 64 << 10])?, 64 << 10);
    Ok(())
}

#[test]
fn a_request_far_beyond_the_bound_is_answered_all_the_same() -> Tried<()> {
    assert_eq!(heard_of(&vec![b'a'; 4 << 20])?, 64 << 10);
    Ok(())
}
