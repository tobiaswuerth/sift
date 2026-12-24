use std::path::{Path, PathBuf};

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConnection, ConnectionCommon, ServerConnection, SideData};
use sift_testkit::papers::{Papers, Subject, authority, issued};
use sift_tls::identity::{Presented, Sourced};
use sift_tls::mistrust::{
    Blemish, LOCKED_KEY, MISORDERED, Mistrust, NO_CERTIFICATE, NO_KEY, OTHER_KEY, UNREAD_CERTIFICATE, UNUSABLE_KEY,
};
use sift_tls::trust::{Trusted, mistrusted, server_name};

type Tried = Result<(), Box<dyn std::error::Error>>;

const CERTIFICATE: &str = "door.pem";
const KEY: &str = "door.key";
const HOST: &str = "127.0.0.1";
const FAR_AHEAD: u64 = 4_102_444_800;
const LONG_AGO: u64 = 1_000_000;

fn papers(seed: u8) -> Papers {
    issued(&Subject { seed, host: HOST, begins: 0, ends: FAR_AHEAD })
}

fn presented(certificate: &str, key: &str) -> Result<Presented, Mistrust> {
    let certificate = Sourced { file: Path::new(CERTIFICATE), bytes: certificate.as_bytes() };
    Presented::read(&certificate, &Sourced { file: Path::new(KEY), bytes: key.as_bytes() })
}

fn renewed(presented: &Presented, certificate: &str, key: &str) -> Result<(), Mistrust> {
    let certificate = Sourced { file: Path::new(CERTIFICATE), bytes: certificate.as_bytes() };
    presented.renew(&certificate, &Sourced { file: Path::new(KEY), bytes: key.as_bytes() })
}

fn trusting(papers: &Papers) -> Result<Trusted, Mistrust> {
    Trusted::read(papers.certificate.as_bytes(), Path::new("trusted.pem"))
}

fn unfit(file: &str, lack: &str) -> Mistrust {
    Mistrust::Unfit { file: PathBuf::from(file), lack: lack.to_owned() }
}

fn carried<From: SideData, To: SideData>(
    from: &mut ConnectionCommon<From>,
    to: &mut ConnectionCommon<To>,
) -> Result<(), rustls::Error> {
    let mut wire = Vec::new();
    while from.wants_write() {
        from.write_tls(&mut wire).map_err(|error| rustls::Error::General(error.to_string()))?;
    }
    let mut rest = wire.as_slice();
    while !rest.is_empty() {
        to.read_tls(&mut rest).map_err(|error| rustls::Error::General(error.to_string()))?;
        to.process_new_packets()?;
    }
    Ok(())
}

fn shown(trusted: &Trusted, presented: &Presented, host: &str) -> Result<Vec<u8>, Mistrust> {
    let mut caller = ClientConnection::new(trusted.config(), server_name(host)?).map_err(|error| mistrusted(&error))?;
    let mut door = ServerConnection::new(presented.config()).map_err(|error| mistrusted(&error))?;
    while caller.is_handshaking() || door.is_handshaking() {
        carried(&mut caller, &mut door).map_err(|error| mistrusted(&error))?;
        carried(&mut door, &mut caller).map_err(|error| mistrusted(&error))?;
    }
    let leaf = caller.peer_certificates().and_then(<[CertificateDer<'_>]>::first);
    Ok(leaf.map_or_default(|leaf| leaf.to_vec()))
}

fn leaf(papers: &Papers) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(CertificateDer::from_pem_slice(papers.certificate.as_bytes())?.to_vec())
}

#[test]
fn a_door_shows_its_certificate_to_a_caller_that_trusts_it() -> Tried {
    let papers = papers(1);
    let door = presented(&papers.certificate, &papers.key)?;
    assert_eq!(shown(&trusting(&papers)?, &door, HOST)?, leaf(&papers)?);
    Ok(())
}

#[test]
fn a_key_of_another_certificate_is_refused_and_the_key_file_named() {
    let refused = presented(&papers(1).certificate, &papers(2).key).err();
    assert_eq!(refused, Some(unfit(KEY, OTHER_KEY)));
    assert_eq!(
        unfit(KEY, OTHER_KEY).to_string(),
        "door.key holds a key that does not belong to the certificate: give the two that were made together"
    );
}

#[test]
fn text_without_a_certificate_is_refused_and_the_certificate_file_named() {
    let key = papers(1).key;
    let hollow = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let broken = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
    let lack = |text: &str| presented(text, &key).err();
    let found = ["", "no certificate here", key.as_str()].map(lack);
    assert_eq!(found, [0; 3].map(|_| Some(unfit(CERTIFICATE, NO_CERTIFICATE))));
    assert_eq!([hollow, broken].map(lack), [0; 2].map(|_| Some(unfit(CERTIFICATE, UNREAD_CERTIFICATE))));
    assert_eq!(
        unfit(CERTIFICATE, UNREAD_CERTIFICATE).to_string(),
        "door.pem holds a certificate that cannot be read: copy the file anew, or have it issued anew with the server's names \
         in it"
    );
    assert_eq!(
        unfit(CERTIFICATE, NO_CERTIFICATE).to_string(),
        "door.pem holds no certificate in PEM: give the certificate file, with its chain if it has one"
    );
}

#[test]
fn a_chain_whose_later_entry_is_no_certificate_is_refused_as_a_whole() {
    let papers = papers(1);
    let hollow = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let chained = format!("{}{hollow}", papers.certificate);
    assert_eq!(presented(&chained, &papers.key).err(), Some(unfit(CERTIFICATE, UNREAD_CERTIFICATE)));
    let twice = format!("{0}{0}", papers.certificate);
    assert_eq!(presented(&twice, &papers.key).err(), None);
}

#[test]
fn a_chain_that_does_not_begin_with_the_certificate_of_the_key_is_told_as_such() {
    let (own, other) = (papers(1), papers(2));
    let turned = format!("{}{}", other.certificate, own.certificate);
    assert_eq!(presented(&turned, &own.key).err(), Some(unfit(CERTIFICATE, MISORDERED)));
    assert_eq!(presented(&turned, &papers(3).key).err(), Some(unfit(KEY, OTHER_KEY)));
    assert_eq!(
        unfit(CERTIFICATE, MISORDERED).to_string(),
        "door.pem holds the certificate of the key behind another one: the server's own certificate comes first, and the key \
         is that one's"
    );
}

#[test]
fn a_mark_of_the_byte_order_before_the_text_is_passed_over() -> Tried {
    let papers = papers(1);
    let marked = |text: &str| format!("\u{feff}{text}");
    let door = presented(&marked(&papers.certificate), &marked(&papers.key))?;
    let trusted = Trusted::read(marked(&papers.certificate).as_bytes(), Path::new("trusted.pem"))?;
    assert_eq!(shown(&trusted, &door, HOST)?, leaf(&papers)?);
    Ok(())
}

#[test]
fn a_key_that_is_locked_with_a_passphrase_is_told_as_such() {
    let certificate = papers(1).certificate;
    let block = |kind: &str, inside: &str| format!("-----BEGIN {kind}-----\n{inside}\n-----END {kind}-----\n");
    let whole = block("ENCRYPTED PRIVATE KEY", "AAAA");
    let headed = block("RSA PRIVATE KEY", "Proc-Type: 4,ENCRYPTED\n\nAAAA");
    let found = [whole, headed].map(|text| presented(&certificate, &text).err());
    assert_eq!(found, [0; 2].map(|_| Some(unfit(KEY, LOCKED_KEY))));
    assert_eq!(
        unfit(KEY, LOCKED_KEY).to_string(),
        "door.key holds a key that is locked with a passphrase: give the key without one"
    );
}

#[test]
fn text_without_a_key_is_refused_and_the_key_file_named() {
    let certificate = papers(1).certificate;
    let found: Vec<Option<Mistrust>> =
        ["", "no key here", certificate.as_str()].iter().map(|text| presented(&certificate, text).err()).collect();
    assert_eq!(found, vec![Some(unfit(KEY, NO_KEY)); 3]);
    assert_eq!(
        unfit(KEY, NO_KEY).to_string(),
        "door.key holds no private key in PEM: give the key that belongs to the certificate"
    );
}

#[test]
fn a_key_that_cannot_sign_is_refused_and_the_key_file_named() {
    let hollow = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
    assert_eq!(presented(&papers(1).certificate, hollow).err(), Some(unfit(KEY, UNUSABLE_KEY)));
    assert_eq!(
        unfit(KEY, UNUSABLE_KEY).to_string(),
        "door.key holds a key of a kind TLS cannot sign with: give an RSA, ECDSA or Ed25519 key"
    );
}

#[test]
fn a_renewed_identity_is_shown_to_the_next_caller_and_the_old_one_no_longer() -> Tried {
    let (first, second) = (papers(1), papers(2));
    let door = presented(&first.certificate, &first.key)?;
    renewed(&door, &second.certificate, &second.key)?;
    assert_eq!(shown(&trusting(&second)?, &door, HOST)?, leaf(&second)?);
    assert_eq!(shown(&trusting(&first)?, &door, HOST).err(), Some(Mistrust::Unvouched("BadSignature".to_owned())));
    Ok(())
}

#[test]
fn a_certificate_that_no_trusted_one_issued_is_told_with_its_cause() -> Tried {
    let papers = papers(1);
    let stranger = issued(&Subject { seed: 6, host: "other.example", begins: 0, ends: FAR_AHEAD });
    let door = presented(&papers.certificate, &papers.key)?;
    let refused = shown(&trusting(&stranger)?, &door, HOST).err();
    assert_eq!(refused, Some(Mistrust::Unvouched("UnknownIssuer".to_owned())));
    Ok(())
}

#[test]
fn a_renewal_that_does_not_fit_is_refused_and_leaves_the_identity_as_it_was() -> Tried {
    let (first, second) = (papers(1), papers(2));
    let door = presented(&first.certificate, &first.key)?;
    assert_eq!(renewed(&door, &second.certificate, &first.key).err(), Some(unfit(KEY, OTHER_KEY)));
    assert_eq!(renewed(&door, "", &second.key).err(), Some(unfit(CERTIFICATE, NO_CERTIFICATE)));
    assert_eq!(shown(&trusting(&first)?, &door, HOST)?, leaf(&first)?);
    Ok(())
}

#[test]
fn a_certificate_past_its_end_is_told_as_expired() -> Tried {
    let ended = issued(&Subject { seed: 4, host: HOST, begins: 0, ends: LONG_AGO });
    let door = presented(&ended.certificate, &ended.key)?;
    assert_eq!(shown(&trusting(&ended)?, &door, HOST).err(), Some(Mistrust::Blemished(Blemish::Expired)));
    assert_eq!(Mistrust::Blemished(Blemish::Expired).to_string(), "the certificate it shows has expired");
    Ok(())
}

#[test]
fn a_certificate_whose_time_has_not_begun_is_told_as_early() -> Tried {
    let early = issued(&Subject { seed: 4, host: HOST, begins: FAR_AHEAD - 1, ends: FAR_AHEAD });
    let door = presented(&early.certificate, &early.key)?;
    assert_eq!(shown(&trusting(&early)?, &door, HOST).err(), Some(Mistrust::Blemished(Blemish::Early)));
    assert_eq!(Mistrust::Blemished(Blemish::Early).to_string(), "the certificate it shows is not valid yet");
    Ok(())
}

#[test]
fn a_certificate_for_another_host_is_told_as_misnamed() -> Tried {
    let other = issued(&Subject { seed: 5, host: "sift.example", begins: 0, ends: FAR_AHEAD });
    let door = presented(&other.certificate, &other.key)?;
    assert_eq!(shown(&trusting(&other)?, &door, HOST).err(), Some(Mistrust::Blemished(Blemish::Misnamed)));
    assert_eq!(shown(&trusting(&other)?, &door, "sift.example")?, leaf(&other)?);
    assert_eq!(Mistrust::Blemished(Blemish::Misnamed).to_string(), "the certificate it shows is for another name");
    Ok(())
}

#[test]
fn an_authoritys_own_certificate_shown_as_a_servers_is_told_as_such() -> Tried {
    let own = authority(&Subject { seed: 7, host: HOST, begins: 0, ends: FAR_AHEAD });
    let door = presented(&own.certificate, &own.key)?;
    assert_eq!(shown(&trusting(&own)?, &door, HOST).err(), Some(Mistrust::Blemished(Blemish::Authority)));
    assert_eq!(
        Mistrust::Blemished(Blemish::Authority).to_string(),
        "the certificate it shows is a certificate authority's own, which cannot stand for a server"
    );
    Ok(())
}

#[test]
fn an_authoritys_certificate_vouches_for_no_certificate_it_did_not_sign() -> Tried {
    let stranger = authority(&Subject { seed: 8, host: "authority.example", begins: 0, ends: FAR_AHEAD });
    let papers = papers(1);
    let door = presented(&papers.certificate, &papers.key)?;
    let refused = shown(&trusting(&stranger)?, &door, HOST).err();
    assert_eq!(refused, Some(Mistrust::Unvouched("UnknownIssuer".to_owned())));
    Ok(())
}
