use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};

use rustls::{ClientConnection, StreamOwned};
use sift_testkit::papers::{Subject, issued};
use sift_testkit::secure::secure_host;
use sift_tls::mistrust::{Mistrust, NO_AUTHORITY};
use sift_tls::trust::{Trusted, server_name};

type Tried = Result<(), Box<dyn std::error::Error>>;

const FILE: &str = "authority.pem";
const FAR_AHEAD: u64 = 4_102_444_800;

fn read(authority: &[u8]) -> Result<Trusted, Mistrust> {
    Trusted::read(authority, Path::new(FILE))
}

fn unfit() -> Mistrust {
    Mistrust::Unfit { file: PathBuf::from(FILE), lack: NO_AUTHORITY.to_owned() }
}

#[test]
fn a_trusted_certificate_greets_the_host_that_shows_it() -> Tried {
    let papers = issued(&Subject { seed: 3, host: "127.0.0.1", begins: 0, ends: FAR_AHEAD });
    let server = secure_host(&papers, |_| b"pong".to_vec())?;
    let trusted = read(papers.certificate.as_bytes())?;
    let session = ClientConnection::new(trusted.config(), server_name(&server.address)?)?;
    let mut secured = StreamOwned::new(session, TcpStream::connect(&server.address)?);
    secured.write_all(b"ping\r\n\r\n")?;
    let mut answered = Vec::new();
    secured.read_to_end(&mut answered)?;
    assert_eq!(answered, b"pong");
    Ok(())
}

#[test]
fn text_without_a_usable_certificate_is_refused_with_the_file_name() {
    let broken = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
    let garbage = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let unended = "-----BEGIN CERTIFICATE-----\nAAAA\n";
    let found: Vec<Option<Mistrust>> =
        ["no certificate here", "", broken, garbage, unended].iter().map(|text| read(text.as_bytes()).err()).collect();
    assert_eq!(found, vec![Some(unfit()); 5]);
    assert_eq!(
        unfit().to_string(),
        "authority.pem holds no certificate in PEM: give the certificate that vouches for the other side's"
    );
}

#[test]
fn a_host_is_read_from_an_address_with_or_without_its_port() -> Tried {
    let addresses = ["example.org:443", "[::1]:443", "example.org", "127.0.0.1:80", "[::1]:1"];
    let hosts = addresses.iter().map(|address| server_name(address)).collect::<Result<Vec<_>, _>>()?;
    let shown: Vec<String> = hosts.iter().map(|host| host.to_str().into_owned()).collect();
    assert_eq!(shown, ["example.org", "::1", "example.org", "127.0.0.1", "::1"]);
    Ok(())
}

#[test]
fn an_address_that_names_no_host_is_refused_as_written() {
    let addresses = ["", ":443", "no host:443", "[]:443"];
    let found: Vec<Option<Mistrust>> = addresses.iter().map(|address| server_name(address).err()).collect();
    let expected: Vec<Option<Mistrust>> =
        addresses.iter().map(|address| Some(Mistrust::Unnamed((*address).to_owned()))).collect();
    assert_eq!(found, expected);
}

#[test]
fn this_machines_store_of_certificates_gives_a_trust() {
    assert_eq!(Trusted::platform().err(), None);
}
