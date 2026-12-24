use std::io;
use std::path::PathBuf;

use rustls::{AlertDescription, CertificateError, ExtendedKeyPurpose, InvalidMessage, PeerIncompatible};
use sift_tls::mistrust::{Blemish, Lapse, Mistrust};
use sift_tls::trust::{broken, mistrusted};

#[test]
fn each_fault_of_the_greeting_is_told_apart() {
    let other = rustls::Error::General("odd".to_owned());
    let (required, presented) = (ExtendedKeyPurpose::ServerAuth, vec![ExtendedKeyPurpose::ClientAuth]);
    let purposed = CertificateError::InvalidPurposeContext { required, presented };
    let found = [
        mistrusted(&rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer)),
        mistrusted(&rustls::Error::InvalidCertificate(CertificateError::InvalidPurpose)),
        mistrusted(&rustls::Error::InvalidCertificate(purposed)),
        mistrusted(&rustls::Error::InvalidCertificate(CertificateError::NotValidYet)),
        mistrusted(&rustls::Error::InvalidMessage(InvalidMessage::InvalidContentType)),
        mistrusted(&rustls::Error::AlertReceived(AlertDescription::ProtocolVersion)),
        mistrusted(&rustls::Error::PeerIncompatible(PeerIncompatible::Tls13RequiredForQuic)),
        mistrusted(&rustls::Error::AlertReceived(AlertDescription::HandshakeFailure)),
        mistrusted(&other),
    ];
    let expected = [
        Mistrust::Unvouched("UnknownIssuer".to_owned()),
        Mistrust::Blemished(Blemish::Aimless),
        Mistrust::Blemished(Blemish::Aimless),
        Mistrust::Blemished(Blemish::Early),
        Mistrust::Lapsed(Lapse::Plain),
        Mistrust::Lapsed(Lapse::Outdated),
        Mistrust::Lapsed(Lapse::Outdated),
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
        broken(&io::Error::new(io::ErrorKind::ConnectionAborted, "aborted")),
        broken(&io::Error::new(io::ErrorKind::BrokenPipe, "the pipe")),
        broken(&io::Error::other("something else")),
    ];
    let expected = [
        Mistrust::Lapsed(Lapse::Plain),
        Mistrust::Lapsed(Lapse::Closed),
        Mistrust::Lapsed(Lapse::Closed),
        Mistrust::Lapsed(Lapse::Closed),
        Mistrust::Lapsed(Lapse::Closed),
        Mistrust::Broken("something else".to_owned()),
    ];
    assert_eq!(found, expected);
}

struct Told {
    mistrust: Mistrust,
    said: &'static str,
    advice: &'static str,
}

const NAME_IT: &str = ": name the certificate that vouches for it with `--certificate FILE`, its authority's or, where it \
                       signed itself, its own";
const AGAIN: &str = ": try again";

fn blemishes() -> [Told; 5] {
    let told = |blemish, said, advice| Told { mistrust: Mistrust::Blemished(blemish), said, advice };
    [
        told(Blemish::Expired, "the certificate it shows has expired", ": its operator gives it a new one"),
        told(
            Blemish::Early,
            "the certificate it shows is not valid yet",
            ": set the clock of this machine right, or wait until the certificate begins",
        ),
        told(
            Blemish::Misnamed,
            "the certificate it shows is for another name",
            ": call it by a name its certificate holds, or have it given a certificate for this name",
        ),
        told(
            Blemish::Authority,
            "the certificate it shows is a certificate authority's own, which cannot stand for a server",
            ": its operator gives it a certificate of its own, issued by that authority or signed by itself without CA:TRUE",
        ),
        told(
            Blemish::Aimless,
            "the certificate it shows is not made for a server",
            ": its operator gives it one that is made to identify a server",
        ),
    ]
}

fn lapses() -> [Told; 4] {
    let told = |lapse, said, advice| Told { mistrust: Mistrust::Lapsed(lapse), said, advice };
    [
        told(
            Lapse::Plain,
            "it does not speak TLS",
            ": its operator gives a sift door a certificate and a key with `sift door`, and starts a model worker of this \
             version with `--certificate` and `--key`",
        ),
        told(Lapse::Closed, "it closed the connection during the TLS greeting", AGAIN),
        told(Lapse::Late, "it did not finish the TLS greeting in time", AGAIN),
        told(Lapse::Outdated, "it has no TLS 1.3", ": its operator brings it up to date"),
    ]
}

fn others() -> [Told; 6] {
    let told = |mistrust, said, advice| Told { mistrust, said, advice };
    let file = PathBuf::from("a.pem");
    [
        told(Mistrust::Unfit { file, lack: "holds nothing".to_owned() }, "a.pem holds nothing", ""),
        told(
            Mistrust::Unread("a.pem is missing".to_owned()),
            "a.pem is missing: give a PEM file that sift may read",
            "",
        ),
        told(
            Mistrust::Rootless("the store is empty".to_owned()),
            "this machine's store of trusted certificates gave none (the store is empty)",
            NAME_IT,
        ),
        told(Mistrust::Unnamed(":1".to_owned()), "`:1` names no host a certificate can be checked against", ""),
        told(
            Mistrust::Unvouched("UnknownIssuer".to_owned()),
            "the certificate it shows is not vouched for by a trusted one (UnknownIssuer)",
            NAME_IT,
        ),
        told(Mistrust::Broken("odd".to_owned()), "the TLS greeting failed: odd", ""),
    ]
}

#[test]
fn every_mistrust_is_one_plain_sentence_and_says_what_to_do() {
    for Told { mistrust, said, advice } in blemishes().into_iter().chain(lapses()).chain(others()) {
        assert_eq!((mistrust.to_string().as_str(), mistrust.advice()), (said, advice));
    }
}

#[test]
fn a_certificate_that_would_say_much_is_told_in_two_hundred_letters() {
    let (signature_algorithm_id, supported_algorithms) = (vec![7; 60_000], Vec::new());
    let odd = CertificateError::UnsupportedSignatureAlgorithmContext { signature_algorithm_id, supported_algorithms };
    let told = mistrusted(&rustls::Error::InvalidCertificate(odd.clone()));
    assert_eq!(told, Mistrust::Unvouched(format!("{odd:?}").chars().take(200).collect()));
}
