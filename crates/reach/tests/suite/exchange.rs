use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Header, Outgoing, Patience, Responded, responded};
use sift_reach::network::Network;
use sift_reach::unanswered::Unanswered;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;
use sift_testkit::listen::Acceptor;
use sift_testkit::papers::{Papers, Subject, issued};
use sift_testkit::secure::secure_host;
use sift_testkit::seeded::Seeded;
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::Trusted;

type Tested = Result<(), Box<dyn std::error::Error>>;

const PATIENT: Duration = Duration::from_secs(60);
const PATIENCE: Patience = Patience { reach: PATIENT, greeting: PATIENT, answer: PATIENT };
const MOST: usize = 256;
const CASES: u64 = 100;
const HELD: Duration = Duration::from_secs(8);
const PAUSE: Duration = Duration::from_millis(50);
const FAR_AHEAD: u64 = 4_102_444_800;
const PLAIN: Outgoing<'_> = Outgoing { address: "", host: "example.org", path: "/a", headers: &[], posted: None };

fn answering(reply: impl Fn() -> Vec<u8> + Send + Sync + 'static) -> std::io::Result<Acceptor> {
    Acceptor::start(move |mut stream: TcpStream| {
        stream.read(&mut [0_u8; 4096]).unwrap_or_default();
        stream.write_all(&reply()).unwrap_or_default();
        stream.shutdown(Shutdown::Write).unwrap_or_default();
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
    })
}

fn asked(address: &str) -> Result<Responded, Unanswered> {
    responded(&Dialer::default(), &Outgoing { address, ..PLAIN }, PATIENCE, &|_peer| Ok(None))
}

fn whole(reply: Vec<u8>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let server = answering(move || reply.clone())?;
    let read = asked(&server.address).and_then(|answered| answered.whole(MOST));
    read.map_err(|unanswered| format!("{unanswered:?}").into())
}

fn sized(count: usize) -> Vec<u8> {
    [format!("HTTP/1.1 200 OK\r\nContent-Length: {count}\r\n\r\n").into_bytes(), vec![b'a'; count]].concat()
}

#[test]
fn a_body_as_long_as_the_bound_is_read_and_one_byte_more_is_refused() -> Tested {
    assert_eq!(whole(sized(MOST))?, vec![b'a'; MOST]);
    let more = whole(sized(MOST.saturating_add(1))).map_err(|error| error.to_string());
    assert_eq!(more, Err("Overlong(\"length limit exceeded\")".to_owned()));
    Ok(())
}

fn chunked(random: &mut Seeded) -> Vec<u8> {
    let mut reply = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for _ in 0..random.below(12) {
        let count = usize::try_from(random.below(60)).unwrap_or(0);
        let said = if random.below(6) == 0 { random.draw() } else { u64::try_from(count).unwrap_or(0) };
        reply.extend(format!("{said:x}\r\n").into_bytes());
        reply.extend(random.bytes(count));
        reply.extend(b"\r\n");
    }
    reply.extend(b"0\r\n\r\n");
    reply
}

fn headed(random: &mut Seeded) -> Vec<u8> {
    let count = usize::try_from(random.below(300)).unwrap_or(0);
    let status = [&b"HTTP/1.1 200 OK"[..], b"HTTP/1.1 99999 OK", b"HTTP/9.9 200 OK", b"HTTP/1.1", b"HTTP/1.1 101 Up"];
    let line: Vec<u8> = match random.below(4) {
        0 => [b"X-A: ".to_vec(), vec![b'a'; count.saturating_mul(4096)]].concat(),
        1 => [b"X-B: ".to_vec(), random.bytes(count)].concat(),
        2 => b"Content-Length: 5".to_vec(),
        _ => b"X-C: c".to_vec(),
    };
    let interim = b"HTTP/1.1 100 Continue\r\n\r\n".repeat(usize::try_from(random.below(2000)).unwrap_or(0));
    let many = line.len() < 64 && random.below(2) == 0;
    let lines = [line, b"\r\n".to_vec()].concat().repeat(if many { count } else { 1 });
    let begun = usize::try_from(random.below(5)).ok().and_then(|place| status.get(place).copied()).unwrap_or_default();
    [interim, begun.to_vec(), b"\r\n".to_vec(), lines, b"\r\nhello".to_vec()].concat()
}

fn trailed(random: &mut Seeded) -> Vec<u8> {
    let count = usize::try_from(random.below(3000)).unwrap_or(0);
    let body = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n".to_vec();
    [body, b"X-Trailer: t\r\n".repeat(count), b"\r\n".to_vec()].concat()
}

fn hostile(random: &mut Seeded) -> Vec<u8> {
    let count = usize::try_from(random.below(600)).unwrap_or(0);
    match random.below(8) {
        5 | 6 => headed(random),
        7 => trailed(random),
        0 => random.bytes(count),
        1 => {
            [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", random.draw()).into(), vec![b'a'; count]].concat()
        }
        2 => [b"HTTP/1.1 200 OK\r\n\r\n".to_vec(), random.bytes(count)].concat(),
        3 => chunked(random),
        _ => sized(count),
    }
}

#[test]
fn hostile_answers_are_read_within_the_bound_or_refused() -> Tested {
    let random = Mutex::new(Seeded::new(0x7265_6163));
    let server = answering(move || hostile(&mut locked(&random)))?;
    let (mut read, mut refused, mut beyond) = (0_u64, 0_u64, Vec::new());
    for case in 0..CASES {
        match asked(&server.address).and_then(|answered| answered.whole(MOST)) {
            Ok(body) if body.len() <= MOST => read = read.saturating_add(1),
            Ok(body) => beyond.push(format!("case {case}: {} bytes", body.len())),
            Err(late @ (Unanswered::Late | Unanswered::Hushed)) => beyond.push(format!("case {case}: {late:?}")),
            Err(_refusal) => refused = refused.saturating_add(1),
        }
    }
    assert_eq!(beyond, Vec::<String>::new());
    assert!(read > 0 && refused > 0, "{read} read, {refused} refused");
    Ok(())
}

#[test]
fn a_call_carries_its_headers_and_its_body_and_the_answer_is_told_apart() -> Tested {
    let heard: Arc<Mutex<Vec<u8>>> = Arc::default();
    let noted = Arc::clone(&heard);
    let server = Acceptor::start(move |mut stream: TcpStream| {
        let mut byte = [0_u8; 1];
        while !locked(&noted).ends_with(b"{}") && stream.read(&mut byte).unwrap_or_default() > 0 {
            locked(&noted).push(byte[0]);
        }
        stream.write_all(b"HTTP/1.1 202 X\r\nX-Kind: note\r\nContent-Length: 5\r\n\r\nhello").unwrap_or_default();
    })?;
    let named = [Header { name: "accept", value: "text/plain" }, Header { name: "x-of", value: "alpha" }];
    let posting = Outgoing { address: &server.address, headers: &named, posted: Some(b"{}"), ..PLAIN };
    let peers = Mutex::new(Vec::new());
    let vouching = |peer| {
        locked(&peers).push(peer);
        Ok(None)
    };
    let answered = responded(&Dialer::default(), &posting, PATIENCE, &vouching).map_err(|said| format!("{said:?}"))?;
    assert_eq!((answered.status(), answered.promised()), (202, 5));
    assert_eq!((answered.header("x-kind"), answered.header("x-none")), (Some("note".to_owned()), None));
    assert_eq!(answered.whole(5).map_err(|said| format!("{said:?}"))?, b"hello");
    let wanted =
        "POST /a HTTP/1.1\r\nhost: example.org\r\naccept: text/plain\r\nx-of: alpha\r\ncontent-length: 2\r\n\r\n{}";
    assert_eq!(String::from_utf8_lossy(&locked(&heard)), wanted);
    assert_eq!(*locked(&peers), [IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    Ok(())
}

fn papers(seed: u8) -> Papers {
    issued(&Subject { seed, host: "127.0.0.1", begins: 0, ends: FAR_AHEAD })
}

fn vouched(address: &str, papers: &Papers, patience: Patience) -> Result<Responded, Unanswered> {
    let trusted = Trusted::read(papers.certificate.as_bytes(), Path::new("authority.pem"));
    let vouching = |_peer: IpAddr| trusted.as_ref().map(|trusted| Some(trusted.clone())).map_err(Clone::clone);
    responded(&Dialer::default(), &Outgoing { address, ..PLAIN }, patience, &vouching)
}

#[test]
fn an_answer_over_tls_is_read_piece_by_piece_and_a_certificate_nobody_vouches_for_is_told() -> Tested {
    let server = secure_host(&papers(1), |asked| {
        let from = asked.lines().next().unwrap_or_default().to_owned();
        format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n{:x}\r\n{from}\r\n0\r\n\r\n",
            from.len()
        )
        .into_bytes()
    })?;
    let mut answered = vouched(&server.address, &papers(1), PATIENCE).map_err(|said| format!("{said:?}"))?;
    let mut two = [0_u8; 2];
    answered.read_exact(&mut two)?;
    let mut rest = String::new();
    answered.read_to_string(&mut rest)?;
    assert_eq!((&two, rest.as_str()), (b"ab", "cGET /a HTTP/1.1"));
    let unknown = vouched(&server.address, &papers(2), PATIENCE).err();
    let unvouched = Mistrust::Unvouched("BadSignature".to_owned());
    assert!(matches!(&unknown, Some(Unanswered::Ungreeted(told)) if *told == unvouched), "{unknown:?}");
    Ok(())
}

#[test]
fn a_body_that_breaks_off_is_of_a_peer_that_is_gone_and_a_malformed_one_of_a_stranger() {
    let said = |reply: &[u8]| whole(reply.to_vec()).map_err(|error| error.to_string());
    let cut = said(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort");
    let ended = "error reading a body from connection: end of file before message length reached";
    assert_eq!(cut, Err(format!("Gone({ended:?})")));
    let odd = said(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nno count\r\n");
    let unread = "Foreign(\"error reading a body from connection: Invalid chunk";
    assert!(odd.as_ref().is_err_and(|told| told.starts_with(unread)), "{odd:?}");
    let vast = said(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffffffffffffffff\r\n");
    let overflown = "Foreign(\"error reading a body from connection: invalid chunk size: overflow\")";
    assert_eq!(vast, Err(overflown.to_owned()));
}

#[test]
fn a_reading_that_breaks_off_is_an_error_and_never_an_end() -> Tested {
    for (reply, said) in [
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort".as_slice(),
            "end of file before message length reached",
        ),
        (b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nno count\r\n", "Invalid chunk"),
    ] {
        let server = answering(move || reply.to_vec())?;
        let asking = Outgoing { address: &server.address, ..PLAIN };
        let answered = responded(&Dialer::default(), &asking, PATIENCE, &|_peer| Ok(None));
        let mut answered = answered.map_err(|unanswered| format!("{unanswered:?}"))?;
        let broken = answered.read_to_end(&mut Vec::new()).map_err(|error| error.to_string());
        assert!(broken.as_ref().is_err_and(|told| told.contains(said)), "{broken:?}");
    }
    Ok(())
}

#[test]
fn an_answer_is_waited_for_from_the_moment_the_call_is_sent() -> Tested {
    let clock = Arc::new(Still::default());
    let server = Acceptor::start(move |mut stream: TcpStream| {
        stream.read(&mut [0_u8; 4096]).unwrap_or_default();
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n").unwrap_or_default();
        Latch::default().closed_after(PAUSE);
        stream.write_all(b"amber").unwrap_or_default();
    })?;
    let slow = |_peer| {
        clock.advance(PATIENT);
        Ok(None)
    };
    let dialer = Dialer::timed(Arc::<Still>::clone(&clock));
    let asking = Outgoing { address: &server.address, ..PLAIN };
    let answered = responded(&dialer, &asking, PATIENCE, &slow).map_err(|unanswered| format!("{unanswered:?}"))?;
    assert_eq!(answered.whole(MOST).map_err(|unanswered| format!("{unanswered:?}")), Ok(b"amber".to_vec()));
    Ok(())
}

#[test]
fn the_whole_answer_has_the_time_that_is_left_and_a_reading_goes_on_while_the_pieces_come() -> Tested {
    let clock = Arc::new(Still::default());
    let told = Arc::new(Latch::default());
    let (held, calls) = (Arc::clone(&told), AtomicUsize::default());
    let server = Acceptor::start(move |mut stream: TcpStream| {
        stream.read(&mut [0_u8; 4096]).unwrap_or_default();
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n").unwrap_or_default();
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            held.closed_after(HELD);
        } else {
            Latch::default().closed_after(PAUSE);
        }
        stream.write_all(b"amber").unwrap_or_default();
    })?;
    let dialer = Dialer::timed(Arc::<Still>::clone(&clock));
    let overdue = || {
        let asking = Outgoing { address: &server.address, ..PLAIN };
        let answered = responded(&dialer, &asking, PATIENCE, &|_peer| Ok(None));
        clock.advance(PATIENT);
        answered.map_err(|unanswered| format!("{unanswered:?}"))
    };
    let late = overdue()?.whole(MOST).map_err(|unanswered| format!("{unanswered:?}"));
    told.release();
    assert_eq!(late, Err("Late".to_owned()));
    let mut read = String::new();
    overdue()?.read_to_string(&mut read)?;
    assert_eq!(read, "amber");
    Ok(())
}

fn silent(latch: &Arc<Latch>, said: &'static [u8]) -> io::Result<Acceptor> {
    let held = Arc::clone(latch);
    Acceptor::start(move |mut stream: TcpStream| {
        stream.write_all(said).unwrap_or_default();
        held.closed_after(HELD);
    })
}

#[test]
fn a_peer_that_falls_silent_is_given_up_after_the_patience_of_that_step() -> Tested {
    let latch = Arc::new(Latch::default());
    let short = Duration::from_millis(100);
    let mute = silent(&latch, b"")?;
    let greeting = vouched(&mute.address, &papers(1), Patience { greeting: short, ..PATIENCE }).err();
    let answering = responded(
        &Dialer::default(),
        &Outgoing { address: &mute.address, ..PLAIN },
        Patience { answer: short, ..PATIENCE },
        &|_peer| Ok(None),
    );
    let answering = answering.err();
    let ungreeted = vouched(&mute.address, &papers(1), Patience { answer: short, ..PATIENCE }).err();
    let begun = silent(&latch, b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc")?;
    let hasty = |answer| {
        let patience = Patience { answer, ..PATIENCE };
        responded(&Dialer::default(), &Outgoing { address: &begun.address, ..PLAIN }, patience, &|_peer| Ok(None))
    };
    let whole = hasty(short).and_then(|answered| answered.whole(MOST)).err();
    let read = hasty(Duration::from_millis(300))
        .map(|mut answered| answered.read_to_end(&mut Vec::new()).map_err(|error| (error.kind(), error.to_string())));
    latch.release();
    assert!(matches!(greeting, Some(Unanswered::Hushed)), "{greeting:?}");
    assert!(matches!(ungreeted, Some(Unanswered::Hushed)), "{ungreeted:?}");
    assert!(matches!(answering, Some(Unanswered::Late)), "{answering:?}");
    assert!(matches!(whole, Some(Unanswered::Late)), "{whole:?}");
    assert_eq!(read.ok(), Some(Err((io::ErrorKind::TimedOut, "it did not answer in time".to_owned()))));
    Ok(())
}

fn refusal(reply: &'static [u8], path: &str) -> Result<Unanswered, Box<dyn std::error::Error>> {
    let server = answering(move || reply.to_vec())?;
    let asking = Outgoing { address: &server.address, path, ..PLAIN };
    let refused = responded(&Dialer::default(), &asking, PATIENCE, &|_peer| Ok(None));
    refused.err().ok_or_else(|| "it was answered".into())
}

#[test]
fn a_peer_that_hangs_up_one_that_speaks_no_http_and_a_call_that_cannot_be_written_are_told_apart() -> Tested {
    let gone = refusal(b"", "/a")?;
    assert!(matches!(gone, Unanswered::Gone(_)), "{gone:?}");
    let foreign = refusal(b"220 mail.example.org ready\r\n\r\n", "/a")?;
    assert!(matches!(foreign, Unanswered::Foreign(_)), "{foreign:?}");
    let unwritten = refusal(b"", "no path at all")?;
    assert!(matches!(unwritten, Unanswered::Unwritten(_)), "{unwritten:?}");
    let nowhere = asked("example.org").err();
    assert!(matches!(nowhere, Some(Unanswered::Unreached(_))), "{nowhere:?}");
    Ok(())
}

struct Aside {
    address: SocketAddr,
}

impl Network for Aside {
    fn places(&self, _address: &str) -> io::Result<Vec<SocketAddr>> {
        Ok(vec![self.address])
    }

    fn connect(&self, place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        TcpStream::connect(place)
    }
}

#[test]
fn a_peer_nobody_can_vouch_for_and_an_address_that_names_no_host_are_told_before_anything_is_said() -> Tested {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&heard);
    let server = Acceptor::start(move |mut stream: TcpStream| {
        stream.read_to_end(&mut locked(&noted)).unwrap_or_default();
    })?;
    let rootless = Mistrust::Rootless("the store is empty".to_owned());
    let known = Outgoing { address: &server.address, ..PLAIN };
    let unvouched = responded(&Dialer::default(), &known, PATIENCE, &|_peer| Err(rootless.clone())).err();
    assert!(matches!(&unvouched, Some(Unanswered::Ungreeted(told)) if *told == rootless), "{unvouched:?}");
    let dialer = Dialer::new(Arc::new(Aside { address: server.address.parse()? }), Arc::new(Still::default()));
    let trusted = Trusted::read(papers(1).certificate.as_bytes(), Path::new("authority.pem"))?;
    let hostless = Outgoing { address: "no host:443", ..PLAIN };
    let unnamed = responded(&dialer, &hostless, PATIENCE, &|_peer| Ok(Some(trusted.clone()))).err();
    let nameless = Mistrust::Unnamed("no host:443".to_owned());
    assert!(matches!(&unnamed, Some(Unanswered::Ungreeted(told)) if *told == nameless), "{unnamed:?}");
    drop(server);
    assert_eq!(*locked(&heard), Vec::<u8>::new());
    Ok(())
}
