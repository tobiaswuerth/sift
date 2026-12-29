use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_fetch::https::{CLIENT, Https, secure};
use sift_fetch::transport::{Arrival, Download, Hurdle, Served, Slice, Transport, Unreached};
use sift_reach::dial::Dialer;
use sift_reach::network::{Network, SystemNetwork};
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;
use sift_testkit::listen::Acceptor;
use sift_testkit::papers::{Papers, Subject, issued};
use sift_testkit::secure::secure_host;
use sift_tls::mistrust::{Lapse, Mistrust};
use sift_tls::trust::Trusted;
use tokio_rustls::rustls::crypto::aws_lc_rs::default_provider;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::support::Tried;

pub(crate) const AGENT: &str = "sift/test";
const SIZE: u64 = 5;
const PATIENT: Duration = Duration::from_secs(5);
const HELD: Duration = Duration::from_secs(8);
const REFUSED_AFTER: Duration = Duration::from_millis(200);
pub(crate) const FAR_AHEAD: u64 = 4_102_444_800;

pub(crate) fn papers_for(host: &str, seed: u8) -> Papers {
    issued(&Subject { seed, host, begins: 0, ends: FAR_AHEAD })
}

pub(crate) fn client(papers: &Papers) -> Tried<Https> {
    let trusted = Trusted::read(papers.certificate.as_bytes(), Path::new("authority.pem"))?;
    Ok(Https::new(trusted, AGENT))
}

struct Hasty;

impl Network for Hasty {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        SystemNetwork.places(address)
    }

    fn connect(&self, place: &SocketAddr, most: Duration) -> io::Result<TcpStream> {
        SystemNetwork.connect(place, most.min(REFUSED_AFTER))
    }
}

fn hasty(papers: &Papers) -> Tried<Https> {
    let trusted = Trusted::read(papers.certificate.as_bytes(), Path::new("authority.pem"))?;
    Ok(Https::through(Dialer::new(Arc::new(Hasty), Arc::new(Still::default())), trusted, AGENT))
}

struct Host {
    server: Acceptor,
    client: Https,
    heard: Arc<Mutex<Vec<String>>>,
}

fn host(named: &str, reply: &'static str) -> Tried<Host> {
    let papers = papers_for(named, 1);
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let noted = Arc::clone(&heard);
    let server = secure_host(&papers, move |asked| {
        locked(&noted).push(asked.to_owned());
        reply.as_bytes().to_vec()
    })?;
    Ok(Host { server, client: client(&papers)?, heard })
}

pub(crate) fn asked(client: &Https, address: &str, from: u64, patience: Duration) -> Result<Arrival, Unreached> {
    client.ask(&Download { address, slice: None, from, length: SIZE, patience })
}

const SLICE: Slice = Slice { first: 100, whole: 900 };

fn spanned(client: &Https, address: &str, from: u64) -> Result<Arrival, Unreached> {
    client.ask(&Download { address, slice: Some(SLICE), from, length: SIZE, patience: PATIENT })
}

struct Got {
    answered: Served,
    body: Vec<u8>,
    head: Vec<String>,
}

fn got(reply: &'static str, path: &str, from: u64) -> Tried<Got> {
    got_by(reply, path, &|client, address| asked(client, address, from, PATIENT))
}

fn got_by(reply: &'static str, path: &str, asking: &dyn Fn(&Https, &str) -> Result<Arrival, Unreached>) -> Tried<Got> {
    let host = host("127.0.0.1", reply)?;
    let address = format!("https://{}{path}", host.server.address);
    let mut arrival = asking(&host.client, &address).map_err(|unreached| unreached.cause)?;
    let mut body = Vec::new();
    arrival.body.read_to_end(&mut body)?;
    let head = locked(&host.heard).clone();
    let written = format!("127.0.0.1:{}", host.server.address.rsplit_once(':').map_or("", |(_, port)| port));
    let head = head.into_iter().map(|head| head.replace(&written, "HOST")).collect();
    Ok(Got { answered: arrival.answered, body, head })
}

#[test]
fn a_success_is_read_whole_and_the_request_says_what_it_wants() -> Tried<()> {
    let found = got("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", "/a/b", 0)?;
    assert_eq!((found.answered, found.body), (Served::Whole, b"hello".to_vec()));
    let head = "GET /a/b HTTP/1.1\r\nhost: HOST\r\nuser-agent: sift/test\r\naccept-encoding: identity\r\n\r\n";
    assert_eq!(found.head, [head]);
    Ok(())
}

#[test]
fn a_request_from_a_byte_asks_for_the_range_and_reads_the_part() -> Tried<()> {
    let reply = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-4/5\r\nContent-Length: 2\r\n\r\nlo";
    let found = got(reply, "/a", 3)?;
    assert_eq!((found.answered, found.body), (Served::Part { from: 3 }, b"lo".to_vec()));
    let head = "GET /a HTTP/1.1\r\nhost: HOST\r\nuser-agent: sift/test\r\naccept-encoding: identity\r\n\
                range: bytes=3-\r\n\r\n";
    assert_eq!(found.head, [head]);
    Ok(())
}

#[test]
fn a_file_inside_an_archive_is_asked_for_by_its_own_bytes_alone() -> Tried<()> {
    let reply = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 103-104/900\r\nContent-Length: 2\r\n\r\nlo";
    let found = got_by(reply, "/a", &|client, address| spanned(client, address, 3))?;
    assert_eq!((found.answered, found.body), (Served::Part { from: 3 }, b"lo".to_vec()));
    let head = "GET /a HTTP/1.1\r\nhost: HOST\r\nuser-agent: sift/test\r\naccept-encoding: identity\r\n\
                range: bytes=103-104\r\n\r\n";
    assert_eq!(found.head, [head]);
    Ok(())
}

#[test]
fn an_answer_for_a_file_inside_an_archive_that_does_not_fit_what_was_asked_for_is_told() -> Tried<()> {
    let answers = [
        ("HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n", Served::Whole),
        ("HTTP/1.1 200 OK\r\nContent-Length: 800\r\n\r\n", Served::Missized { length: 900, said: 800 }),
        (
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 100-104/901\r\n\r\n",
            Served::Missized { length: 900, said: 901 },
        ),
        (
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 100-105/900\r\n\r\n",
            Served::Missized { length: 5, said: 6 },
        ),
        ("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-4/900\r\n\r\n", Served::Refused(206)),
        ("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 101-104/900\r\n\r\n", Served::Part { from: 1 }),
        ("HTTP/1.1 206 Partial Content\r\n\r\n", Served::Refused(206)),
    ];
    for (reply, answered) in answers {
        let host = host("127.0.0.1", reply)?;
        let address = format!("https://{}/a", host.server.address);
        let arrival = spanned(&host.client, &address, 0).map_err(|unreached| unreached.cause)?;
        assert_eq!(arrival.answered, answered, "{reply}");
    }
    Ok(())
}

#[test]
fn an_address_without_a_path_asks_for_the_root_and_trailers_are_skipped() -> Tried<()> {
    let reply =
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTrailer: x-end\r\n\r\n2\r\nhi\r\n0\r\nx-end: 1\r\n\r\n";
    let found = got(reply, "", 0)?;
    assert_eq!((found.answered, found.body), (Served::Whole, b"hi".to_vec()));
    assert_eq!(
        found.head.first().and_then(|head| head.lines().next().map(str::to_owned)),
        Some("GET / HTTP/1.1".to_owned())
    );
    Ok(())
}

fn answered(reply: &'static str) -> Tried<Served> {
    Ok(got(reply, "/a", 0)?.answered)
}

#[test]
fn statuses_and_their_headers_are_told_apart() -> Tried<()> {
    let ranges = [
        "HTTP/1.1 206 Partial Content\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes */5\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 206 Partial Content\r\nContent-Range: items 1-2/5\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 99999999999999999999-2/5\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 302 Found\r\nLocation: https://mirror.example.org/x\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 201 Created\r\nLocation: https://mirror.example.org/x\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
    ];
    let told = ranges.into_iter().map(answered).collect::<Tried<Vec<_>>>()?;
    let expected = [
        Served::Refused(206),
        Served::Refused(206),
        Served::Refused(206),
        Served::Missized { length: 5, said: 3 },
        Served::Moved("https://mirror.example.org/x".to_owned()),
        Served::Refused(302),
        Served::Refused(201),
        Served::Refused(404),
    ];
    assert_eq!(told, expected);
    Ok(())
}

pub(crate) fn unreached(client: &Https, address: &str) -> Option<Unreached> {
    asked(client, address, 0, PATIENT).err()
}

#[test]
fn an_address_that_is_not_https_is_not_reached() -> Tried<()> {
    let client = client(&papers_for("127.0.0.1", 1))?;
    let told: Vec<Option<Unreached>> =
        ["http://example.org/a", "https:///a"].iter().map(|address| unreached(&client, address)).collect();
    let refused = |address: &str| {
        Some(Unreached {
            hurdle: Hurdle::Network,
            host: address.to_owned(),
            cause: "it is no HTTPS address".to_owned(),
        })
    };
    assert_eq!(told, [refused("http://example.org/a"), refused("https:///a")]);
    Ok(())
}

#[test]
fn a_certificate_that_is_not_trusted_is_told() -> Tried<()> {
    let host = host("127.0.0.1", "")?;
    let client = client(&papers_for("127.0.0.1", 2))?;
    let found = unreached(&client, &format!("https://{}/a", host.server.address));
    let cause = Mistrust::Unvouched("BadSignature".to_owned()).to_string();
    assert_eq!(found, Some(Unreached { hurdle: Hurdle::Greeting, host: host.server.address, cause }));
    Ok(())
}

#[test]
fn a_host_that_does_not_speak_tls_is_told() -> Tried<()> {
    let server = Acceptor::start(|mut stream: TcpStream| {
        stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap_or_default();
        stream.shutdown(Shutdown::Write).unwrap_or_default();
        io::copy(&mut stream, &mut io::sink()).unwrap_or_default();
    })?;
    let client = client(&papers_for("127.0.0.1", 1))?;
    let found = unreached(&client, &format!("https://{}/a", server.address));
    assert_eq!(
        found,
        Some(Unreached {
            hurdle: Hurdle::Greeting,
            host: server.address,
            cause: Mistrust::Lapsed(Lapse::Plain).to_string()
        })
    );
    Ok(())
}

#[test]
fn a_port_that_nobody_listens_on_is_not_reached() -> Tried<()> {
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?.to_string();
    let client = hasty(&papers_for("127.0.0.1", 1))?;
    let found = unreached(&client, &format!("https://{address}/a"));
    assert_eq!(found.map(|unreached| unreached.host), Some(address));
    Ok(())
}

#[test]
fn a_name_is_tried_at_each_of_its_addresses() -> Tried<()> {
    let host = host("localhost", "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello")?;
    let port = host.server.address.rsplit_once(':').map_or("", |(_, port)| port);
    let address = format!("https://localhost:{port}/a");
    let client = hasty(&papers_for("localhost", 1))?;
    let arrival = asked(&client, &address, 0, PATIENT).map_err(|unreached| unreached.cause)?;
    assert_eq!(arrival.answered, Served::Whole);
    Ok(())
}

#[test]
fn a_server_that_never_answers_is_given_up_after_the_patience() -> Tried<()> {
    let latch = Arc::new(Latch::default());
    let held = Arc::clone(&latch);
    let papers = papers_for("127.0.0.1", 1);
    let server = secure_host(&papers, move |_| {
        held.closed_after(HELD);
        Vec::new()
    })?;
    let found = asked(&client(&papers)?, &format!("https://{}/a", server.address), 0, Duration::from_millis(500));
    latch.release();
    let cause = "it did not answer in time".to_owned();
    assert_eq!(found.err(), Some(Unreached { hurdle: Hurdle::Answer, host: server.address, cause }));
    Ok(())
}

fn stalling(papers: &Papers, latch: Arc<Latch>) -> Tried<Acceptor> {
    let chain = CertificateDer::pem_slice_iter(papers.certificate.as_bytes()).collect::<Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_slice(papers.key.as_bytes())?;
    let building =
        ServerConfig::builder_with_provider(Arc::new(default_provider())).with_safe_default_protocol_versions()?;
    let config = Arc::new(building.with_no_client_auth().with_single_cert(chain, key)?);
    Ok(Acceptor::start(move |stream| {
        let Ok(session) = ServerConnection::new(Arc::clone(&config)) else { return };
        let mut secured = StreamOwned::new(session, stream);
        let mut head = [0_u8; 4096];
        secured.read(&mut head).unwrap_or_default();
        secured.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc").unwrap_or_default();
        secured.flush().unwrap_or_default();
        latch.closed_after(HELD);
    })?)
}

#[test]
fn a_body_that_never_ends_is_a_timed_out_read() -> Tried<()> {
    let latch = Arc::new(Latch::default());
    let papers = papers_for("127.0.0.1", 1);
    let server = stalling(&papers, Arc::clone(&latch))?;
    let address = format!("https://{}/a", server.address);
    let mut arrival =
        asked(&client(&papers)?, &address, 0, Duration::from_millis(500)).map_err(|unreached| unreached.cause)?;
    let mut body = [0_u8; 3];
    arrival.body.read_exact(&mut body)?;
    let late = arrival.body.read(&mut body).map_err(|error| error.kind());
    latch.release();
    assert_eq!(late, Err(io::ErrorKind::TimedOut));
    Ok(())
}

#[test]
fn the_platform_transport_is_built_from_this_machines_store() {
    assert_eq!(Https::platform(CLIENT).err(), None);
    assert_eq!(secure().err(), None);
}

#[test]
fn an_answer_whose_stated_size_is_not_the_file_is_told_as_missized() -> Tried<()> {
    let page = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nnot found";
    assert_eq!(answered(page)?, Served::Missized { length: 5, said: 9 });
    let parts = [
        ("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-4/7\r\nContent-Length: 2\r\n\r\nlo", 7),
        ("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/*\r\nContent-Length: 2\r\n\r\nlo", 6),
        ("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-4/5\r\nContent-Length: 1\r\n\r\nl", 4),
    ];
    for (reply, said) in parts {
        assert_eq!(got(reply, "/a", 3)?.answered, Served::Missized { length: 5, said }, "{reply}");
    }
    let open = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-/*\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nlo\r\n0\r\n\r\n";
    assert_eq!(got(open, "/a", 3)?.answered, Served::Part { from: 3 });
    Ok(())
}

#[test]
fn a_packed_answer_is_told_as_encoded_with_its_coding_cleaned_and_an_identity_one_is_read() -> Tried<()> {
    let packed = "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 5\r\n\r\nhello";
    assert_eq!(answered(packed)?, Served::Encoded("gzip".to_owned()));
    let long = "HTTP/1.1 206 Partial Content\r\nContent-Encoding: b r\tbrbrbrbrbrbrbrbrbrbrbrbrbrbrbrbrbr\r\nContent-Range: bytes 3-4/5\r\n\r\n";
    assert_eq!(got(long, "/a", 3)?.answered, Served::Encoded("br".repeat(16)));
    let plain = "HTTP/1.1 200 OK\r\nContent-Encoding: Identity\r\nContent-Length: 5\r\n\r\nhello";
    assert_eq!(answered(plain)?, Served::Whole);
    let refused = "HTTP/1.1 404 Not Found\r\nContent-Encoding: gzip\r\nContent-Length: 0\r\n\r\n";
    assert_eq!(answered(refused)?, Served::Refused(404));
    Ok(())
}

#[test]
fn a_host_that_answers_with_nothing_or_no_http_was_reached_and_is_told_as_one_that_gave_no_answer() -> Tried<()> {
    for reply in ["", "220 mail.example.org ready\r\n\r\n"] {
        let host = host("127.0.0.1", reply)?;
        let found = unreached(&host.client, &format!("https://{}/a", host.server.address));
        assert_eq!(found.map(|unreached| unreached.hurdle), Some(Hurdle::Answer), "{reply}");
    }
    Ok(())
}

#[test]
fn an_answer_that_sends_on_is_told_with_its_address_and_any_other_with_its_status() -> Tried<()> {
    let sent_on = |status: u16| -> Tried<Served> {
        let reply = format!("HTTP/1.1 {status} X\r\nLocation: /b\r\nContent-Length: 0\r\n\r\n");
        Ok(got(reply.leak(), "/a", 0)?.answered)
    };
    for status in [300, 301, 307, 308, 399] {
        assert_eq!(sent_on(status)?, Served::Moved("/b".to_owned()));
    }
    for status in [299, 400, 404, 503] {
        assert_eq!(sent_on(status)?, Served::Refused(status));
    }
    assert_eq!(got("HTTP/1.1 304 X\r\n\r\n", "/a", 0)?.answered, Served::Refused(304));
    Ok(())
}
