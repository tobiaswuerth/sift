use std::error::Error;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::Asker;
use sift_core::num::far as index;
use sift_engine::access::Rights;
use sift_engine::call::Call;
use sift_engine::config::{Remote, Secret};
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_reach::exchange::PULSE_EVERY;
use sift_serve::far::HttpFar;
use sift_serve::host::DoorWaits;
use sift_testkit::listen::Acceptor;
use sift_testkit::papers::{Papers, Subject, authority, issued};
use sift_testkit::seeded::Seeded;
use sift_testkit::wire::request;

use crate::raw::{sent, talked};
use crate::rig::{ANY_PORT, BRIEF, Given, Hosted, Rig, Tested, at, granted, json};

pub(crate) const HOST: &str = "127.0.0.1";
pub(crate) const FAR_AHEAD: u64 = 4_102_444_800;
const LONG_AGO: u64 = 1_000_000;
const PATIENCE: Duration = Duration::from_secs(9);
const SECRET: &str = "net-secret";
const SEED: u64 = 0x5eed_0236;
const GREETINGS: u64 = 120;
const MOST_BYTES: u64 = 300;
const HANDSHAKE: u8 = 0x16;
const ALERT: u8 = 0x15;
const OLD_VERSION: [u8; 2] = [0x03, 0x03];
const ONE_SUITE: [u8; 4] = [0x00, 0x02, 0xc0, 0x2f];
const NO_COMPRESSION: [u8; 2] = [0x01, 0x00];
const NO_NEWER_VERSION: [u8; 7] = [ALERT, 0x03, 0x03, 0x00, 0x02, 0x02, 0x46];
const HANDSHAKE_FAILURE: [u8; 7] = [ALERT, 0x03, 0x03, 0x00, 0x02, 0x02, 0x28];
pub(crate) const TLS_ONLY: &str = "this door speaks TLS only: call it over https, and trust the certificate it shows";
const UNVOUCHED: &str = "the certificate it shows is not vouched for by a trusted one";
const NAME_IT: &str = "name the certificate that vouches for it with `--certificate FILE`, its authority's or, where it \
                       signed itself, its own";

pub(crate) fn papers(seed: u8, host: &str) -> Papers {
    issued(&Subject { seed, host, begins: 0, ends: FAR_AHEAD })
}

pub(crate) fn laid(rig: &Rig, name: &str, text: &str) -> Result<PathBuf, Fault> {
    rig.home.put(name, text.as_bytes())?;
    Ok(rig.home.folder.join(name))
}

pub(crate) struct Secured {
    pub(crate) hosted: Hosted,
    pub(crate) listen: String,
    pub(crate) certificate: PathBuf,
}

pub(crate) fn secured(shown: &Papers) -> Result<Secured, Box<dyn Error>> {
    secured_within(shown, DoorWaits::default())
}

fn secured_within(shown: &Papers, waits: DoorWaits) -> Result<Secured, Box<dyn Error>> {
    let rig = Rig::new()?;
    let certificate = laid(&rig, "door.pem", &shown.certificate)?;
    let key = laid(&rig, "door.key", &shown.key)?;
    let far = Arc::new(HttpFar::new(&rig.home));
    let named = certificate.clone();
    let hosted = Hosted::waiting(rig, far, waits, |config| {
        config.listen = Some(ANY_PORT.to_owned());
        config.certificate = Some(named);
        config.key = Some(key);
    })?;
    let remote = Given { name: "remote", collections: &["alpha"], rights: Rights::default(), secret: SECRET };
    granted(&hosted.rig.home, &remote)?;
    let listen = hosted.network()?;
    Ok(Secured { hosted, listen, certificate })
}

fn door(address: &str, certificate: Option<&Path>) -> Remote {
    Remote {
        address: address.to_owned(),
        token: Secret::new(SECRET),
        collection: "alpha".to_owned(),
        certificate: certificate.map(Path::to_path_buf),
    }
}

fn named(reply: Result<Reply, Fault>) -> Result<Vec<String>, Fault> {
    let reply = reply?;
    let Reply::Collections(found) = reply else { return Err(Fault::Failed(format!("{reply:?}"))) };
    Ok(found.into_iter().map(|one| one.name).collect())
}

impl Secured {
    pub(crate) fn called(&self, certificate: Option<&Path>) -> Result<Vec<String>, Fault> {
        let far = HttpFar::new(&self.hosted.rig.home);
        named(far.call(
            &door(&self.listen, certificate),
            &Call::Collections,
            CallWait::Within(PATIENCE),
            &Asker::default(),
        ))
    }

    fn ungreeted(&self, cause: &str) -> Fault {
        Fault::Unreachable(format!("{} was not greeted over TLS: {cause}", self.listen))
    }
}

#[test]
fn a_caller_that_trusts_the_doors_certificate_is_answered_over_tls() -> Tested {
    let door = secured(&papers(1, HOST))?;
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    Ok(())
}

#[test]
fn a_key_on_disk_that_no_longer_fits_is_told_in_status_while_the_door_goes_on() -> Tested {
    let door = secured(&papers(1, HOST))?;
    let line = |told: &serde_json::Value| ["ends", "state"].map(|name| at(told, &format!("/certificate/{name}")));
    let (_, sound) = door.hosted.value("/v1/status", "{}")?;
    assert_eq!(line(&sound), ["2100-01-01 00:00:00 UTC", "sound"]);
    let key = laid(&door.hosted.rig, "door.key", &papers(2, HOST).key)?;
    let (_, told) = door.hosted.value("/v1/status", "{}")?;
    let said = format!(
        "`door.key`: {} holds a key that does not belong to the certificate: give the two that were made together",
        key.display()
    );
    assert_eq!(line(&told), ["2100-01-01 00:00:00 UTC".to_owned(), said]);
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    Ok(())
}

#[test]
fn a_certificate_for_another_name_is_refused_in_one_sentence() -> Tested {
    let door = secured(&papers(1, "sift.example"))?;
    let cause = "the certificate it shows is for another name: call it by a name its certificate holds, or have it \
                 given a certificate for this name";
    assert_eq!(door.called(Some(&door.certificate)), Err(door.ungreeted(cause)));
    Ok(())
}

#[test]
fn a_certificate_past_its_end_is_refused_in_one_sentence() -> Tested {
    let door = secured(&issued(&Subject { seed: 1, host: HOST, begins: 0, ends: LONG_AGO }))?;
    let cause = "the certificate it shows has expired: its operator gives it a new one";
    assert_eq!(door.called(Some(&door.certificate)), Err(door.ungreeted(cause)));
    Ok(())
}

#[test]
fn a_certificate_no_trusted_one_issued_is_refused_in_one_sentence() -> Tested {
    let door = secured(&papers(1, HOST))?;
    let other = laid(&door.hosted.rig, "other.pem", &papers(2, "other.example").certificate)?;
    let cause = format!("{UNVOUCHED} (UnknownIssuer): {NAME_IT}");
    assert_eq!(door.called(Some(&other)), Err(door.ungreeted(&cause)));
    Ok(())
}

#[test]
fn a_caller_that_speaks_plain_http_is_told_so_in_plain_http_and_the_door_goes_on() -> Tested {
    let door = secured(&papers(1, HOST))?;
    let answered = request(&door.listen, "/v1/collections", Some(SECRET), "{}")?;
    assert_eq!(answered.status, 400);
    assert_eq!(at(&json(&answered.body)?, "/error"), TLS_ONLY);
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    Ok(())
}

#[test]
fn a_sift_that_names_no_certificate_for_a_tls_door_on_its_own_machine_is_told_what_to_do() -> Tested {
    let door = secured(&papers(1, HOST))?;
    assert_eq!(door.called(None), Err(Fault::Misasked(TLS_ONLY.to_owned())));
    Ok(())
}

#[test]
fn a_caller_that_expects_tls_from_a_plain_door_is_told_that_it_speaks_none() -> Tested {
    let hosted = Hosted::doored()?;
    let listen = hosted.network()?;
    let trusted = laid(&hosted.rig, "far.pem", &papers(1, HOST).certificate)?;
    let far = HttpFar::new(&hosted.rig.home);
    let refused =
        far.call(&door(&listen, Some(&trusted)), &Call::Collections, CallWait::Within(PATIENCE), &Asker::default());
    let cause = "it does not speak TLS: its operator gives a sift door a certificate and a key with `sift door`, and \
                 an agent with `sift agent --listen`, `--certificate` and `--key`";
    assert_eq!(refused, Err(Fault::Unreachable(format!("{listen} was not greeted over TLS: {cause}"))));
    Ok(())
}

#[test]
fn a_door_that_shows_an_authoritys_own_certificate_is_refused_with_what_its_operator_must_do() -> Tested {
    let door = secured(&authority(&Subject { seed: 1, host: HOST, begins: 0, ends: FAR_AHEAD }))?;
    let cause = "the certificate it shows is a certificate authority's own, which cannot stand for a server: its \
                 operator gives it a certificate of its own, issued by that authority or signed by itself \
                 without CA:TRUE";
    assert_eq!(door.called(Some(&door.certificate)), Err(door.ungreeted(cause)));
    Ok(())
}

#[test]
fn a_far_door_that_closes_during_the_greeting_is_told_as_closed_not_as_plain() -> Tested {
    let rig = Rig::new()?;
    let trusted = laid(&rig, "far.pem", &papers(1, HOST).certificate)?;
    let closing = Acceptor::start(|stream| {
        if heard(&stream) > 0 {
            stream.shutdown(std::net::Shutdown::Both).unwrap_or_default();
        }
    })?;
    let refused = HttpFar::new(&rig.home).call(
        &door(&closing.address, Some(&trusted)),
        &Call::Collections,
        CallWait::Within(PATIENCE),
        &Asker::default(),
    );
    let cause = "it closed the connection during the TLS greeting: try again";
    assert_eq!(refused, Err(Fault::Unreachable(format!("{} was not greeted over TLS: {cause}", closing.address))));
    Ok(())
}

fn old_greeting() -> Vec<u8> {
    let hello = [OLD_VERSION.as_slice(), &[7; 32], &[0], &ONE_SUITE, &NO_COMPRESSION].concat();
    let length = u8::try_from(hello.len()).unwrap_or(u8::MAX);
    let handshake = [[0x01, 0x00, 0x00, length].as_slice(), &hello].concat();
    let whole = u8::try_from(handshake.len()).unwrap_or(u8::MAX);
    [[HANDSHAKE, 0x03, 0x01, 0x00, whole].as_slice(), &handshake].concat()
}

#[test]
fn a_caller_without_tls_1_3_is_refused_with_a_fatal_alert() -> Tested {
    let door = secured(&papers(1, HOST))?;
    assert_eq!(talked(&door.listen, &old_greeting())?, HANDSHAKE_FAILURE);
    Ok(())
}

fn heard(mut stream: &std::net::TcpStream) -> usize {
    let mut greeting = [0_u8; 4096];
    stream.read(&mut greeting).unwrap_or(0)
}

#[test]
fn a_far_door_without_tls_1_3_is_told_as_out_of_date() -> Tested {
    let rig = Rig::new()?;
    let trusted = laid(&rig, "far.pem", &papers(1, HOST).certificate)?;
    let outdated = Acceptor::start(|stream| {
        if heard(&stream) > 0 {
            (&stream).write_all(&NO_NEWER_VERSION).unwrap_or_default();
        }
    })?;
    let refused = HttpFar::new(&rig.home).call(
        &door(&outdated.address, Some(&trusted)),
        &Call::Collections,
        CallWait::Within(PATIENCE),
        &Asker::default(),
    );
    let cause = "it has no TLS 1.3: its operator brings it up to date";
    let said = format!("{} was not greeted over TLS: {cause}", outdated.address);
    assert_eq!(refused, Err(Fault::Unreachable(said)));
    Ok(())
}

#[test]
fn a_far_door_that_breaks_the_greeting_off_another_way_is_told_with_what_it_said() -> Tested {
    let rig = Rig::new()?;
    let trusted = laid(&rig, "far.pem", &papers(1, HOST).certificate)?;
    let breaking = Acceptor::start(|stream| {
        if heard(&stream) > 0 {
            (&stream).write_all(&HANDSHAKE_FAILURE).unwrap_or_default();
        }
    })?;
    let refused = HttpFar::new(&rig.home).call(
        &door(&breaking.address, Some(&trusted)),
        &Call::Collections,
        CallWait::Within(PATIENCE),
        &Asker::default(),
    );
    let cause = "the TLS greeting failed: received fatal alert: HandshakeFailure";
    assert_eq!(refused, Err(Fault::Unreachable(format!("{} was not greeted over TLS: {cause}", breaking.address))));
    Ok(())
}

#[test]
fn a_caller_that_stalls_its_greeting_is_dropped_while_others_are_answered() -> Tested {
    let door = secured_within(&papers(1, HOST), DoorWaits { greeting: BRIEF, ..DoorWaits::default() })?;
    let stalled = sent(&door.listen, &[HANDSHAKE])?;
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    assert_eq!(crate::raw::drained(&stalled)?, Vec::<u8>::new());
    Ok(())
}

#[test]
fn a_caller_that_leaves_without_a_word_is_let_go() -> Tested {
    let door = secured(&papers(1, HOST))?;
    assert_eq!(talked(&door.listen, &[])?, Vec::<u8>::new());
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    Ok(())
}

#[test]
fn a_far_door_that_never_answers_the_greeting_ends_the_call_at_its_deadline() -> Tested {
    let rig = Rig::new()?;
    let trusted = laid(&rig, "far.pem", &papers(1, HOST).certificate)?;
    let silent = Acceptor::start(|stream| {
        let mut unread = Vec::new();
        (&stream).read_to_end(&mut unread).unwrap_or_default();
    })?;
    let far = HttpFar::reaching(&rig.home, IpAddr::is_loopback, BRIEF, PULSE_EVERY);
    let refused = far.call(
        &door(&silent.address, Some(&trusted)),
        &Call::Collections,
        CallWait::Within(BRIEF * 60),
        &Asker::default(),
    );
    let said = format!("{} did not finish the TLS greeting within 400 ms: try again", silent.address);
    assert_eq!(refused, Err(Fault::Unreachable(said)));
    Ok(())
}

#[test]
fn a_door_on_another_machine_without_a_named_certificate_is_checked_against_this_machines_store() -> Tested {
    let door = secured(&papers(1, HOST))?;
    let far = HttpFar::reaching(&door.hosted.rig.home, |_peer| false, PATIENCE, PULSE_EVERY);
    let refused = door.ungreeted(&format!("{UNVOUCHED} (UnknownIssuer): {NAME_IT}"));
    for _again in 0..2 {
        let called = named(far.call(
            &self::door(&door.listen, None),
            &Call::Collections,
            CallWait::Within(PATIENCE),
            &Asker::default(),
        ));
        assert_eq!(called, Err(refused.clone()));
    }
    Ok(())
}

#[test]
fn a_named_certificate_that_is_missing_or_holds_none_is_refused_before_any_call() -> Tested {
    let rig = Rig::new()?;
    let (absent, empty) = (rig.home.folder.join("absent.pem"), laid(&rig, "empty.pem", "no certificate")?);
    let far = HttpFar::new(&rig.home);
    let role = "the certificate named for 127.0.0.1:1";
    let missing = format!("{role}: {} is missing: give a PEM file that sift may read", absent.display());
    let hollow = format!(
        "{role}: {} holds no certificate in PEM: give the certificate that vouches for the other side's",
        empty.display()
    );
    let called = |file: &Path| {
        far.call(&door("127.0.0.1:1", Some(file)), &Call::Collections, CallWait::Within(PATIENCE), &Asker::default())
    };
    assert_eq!(called(&absent), Err(Fault::Refused(missing)));
    assert_eq!(called(&empty), Err(Fault::Refused(hollow)));
    Ok(())
}

fn scattered(rng: &mut Seeded) -> Vec<u8> {
    let count = index(rng.below(MOST_BYTES));
    rng.bytes(count)
}

fn hostile_greeting(rng: &mut Seeded) -> Vec<u8> {
    let old = old_greeting();
    match rng.below(6) {
        0 => scattered(rng),
        1 => [vec![HANDSHAKE], scattered(rng)].concat(),
        2 => [vec![HANDSHAKE, 0x03, 0x01, 0xff, 0xff], scattered(rng)].concat(),
        3 => old.iter().copied().take(index(rng.below(50))).collect(),
        4 => {
            let flipped = index(rng.below(50));
            old.iter().enumerate().map(|(place, byte)| if place == flipped { !*byte } else { *byte }).collect()
        }
        _ => [b"POST /v1/status HTTP/1.1\r\n".to_vec(), scattered(rng)].concat(),
    }
}

fn turned_away(answer: &[u8]) -> bool {
    let alerted = answer.first() == Some(&ALERT) && answer.len() == NO_NEWER_VERSION.len();
    answer.is_empty() || alerted || answer.starts_with(b"HTTP/1.1 400 ")
}

#[test]
fn hostile_greetings_are_turned_away() -> Tested {
    let door = secured(&papers(1, HOST))?;
    let mut rng = Seeded::new(SEED);
    let mut let_in = Vec::new();
    for _ in 0..GREETINGS {
        let greeting = hostile_greeting(&mut rng);
        let answer = talked(&door.listen, &greeting)?;
        if !turned_away(&answer) {
            let_in.push(greeting);
        }
    }
    assert_eq!(let_in, Vec::<Vec<u8>>::new());
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    Ok(())
}
