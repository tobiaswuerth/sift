use std::io;
use std::path::PathBuf;

use rustls::{AlertDescription, CertificateError, InvalidMessage, PeerIncompatible};
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::{broken, mistrusted};

#[test]
fn each_fault_of_the_greeting_is_told_apart() {
    let other = rustls::Error::General("odd".to_owned());
    let found = [
        mistrusted(&rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer)),
        mistrusted(&rustls::Error::InvalidMessage(InvalidMessage::InvalidContentType)),
        mistrusted(&rustls::Error::AlertReceived(AlertDescription::ProtocolVersion)),
        mistrusted(&rustls::Error::PeerIncompatible(PeerIncompatible::Tls13RequiredForQuic)),
        mistrusted(&rustls::Error::AlertReceived(AlertDescription::HandshakeFailure)),
        mistrusted(&other),
    ];
    let expected = [
        Mistrust::Unvouched("UnknownIssuer".to_owned()),
        Mistrust::Plain,
        Mistrust::Outdated,
        Mistrust::Outdated,
        Mistrust::Broken(rustls::Error::AlertReceived(AlertDescription::HandshakeFailure).to_string()),
        Mistrust::Broken(other.to_string()),
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_fault_of_the_connection_is_read_from_the_error_it_carries() {
    let carried = io::Error::other(rustls::Error::InvalidMessage(InvalidMessage::InvalidContentType));
    let found = [
        broken(&carried),
        broken(&io::Error::new(io::ErrorKind::UnexpectedEof, "eof")),
        broken(&io::Error::new(io::ErrorKind::ConnectionReset, "reset")),
        broken(&io::Error::other("something else")),
    ];
    let expected = [
        Mistrust::Plain,
        Mistrust::Plain,
        Mistrust::Broken("reset".to_owned()),
        Mistrust::Broken("something else".to_owned()),
    ];
    assert_eq!(found, expected);
}

#[test]
fn every_mistrust_is_one_plain_sentence() {
    let cases = [
        Mistrust::Unfit { file: PathBuf::from("a.pem"), lack: "holds nothing".to_owned() },
        Mistrust::Rootless("the store is empty".to_owned()),
        Mistrust::Unnamed(":1".to_owned()),
        Mistrust::Unvouched("UnknownIssuer".to_owned()),
        Mistrust::Plain,
        Mistrust::Outdated,
        Mistrust::Broken("reset".to_owned()),
    ];
    let shown: Vec<String> = cases.iter().map(ToString::to_string).collect();
    let expected = [
        "a.pem holds nothing",
        "this machine's store of trusted certificates gave none (the store is empty): without one no server can be \
         trusted",
        "`:1` names no host a certificate can be checked against: write host:port",
        "the certificate it shows is not vouched for by a trusted one (UnknownIssuer): trust the certificate it \
         shows, or its authority",
        "it does not speak TLS: give it a certificate and a key",
        "it has no TLS 1.3: bring it up to date",
        "the TLS greeting failed: reset",
    ];
    assert_eq!(shown, expected);
}
