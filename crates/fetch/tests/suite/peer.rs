use std::io::{self, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_fetch::https::Https;
use sift_fetch::transport::{Download, Hurdle, Transport, Unreached};
use sift_testkit::latch::Latch;
use sift_testkit::listen::Acceptor;
use sift_testkit::papers::{Papers, Subject, issued};
use sift_testkit::secure::secure_host;
use sift_testkit::seeded::Seeded;
use sift_tls::mistrust::{Blemish, Lapse, Mistrust};

use crate::hostile::judged;
use crate::support::{Meddled, Tried, address_of, stocked};
use crate::wire::{FAR_AHEAD, asked, client, papers_for, unreached};

const LOCAL: &str = "127.0.0.1";
const NO_TLS_1_2: [u8; 7] = [0x15, 0x03, 0x03, 0x00, 0x02, 0x02, 0x46];
const HELD: Duration = Duration::from_secs(8);
const SHORT_PATIENCE: Duration = Duration::from_millis(500);
const BY_HAND: &str = "copy the folder from the sift home of a machine that has it";
const NETWORK_ADVICE: &str = "connect this machine to the network";
const LONGEST_SENTENCE: usize = 4 << 10;
const LONG_LOCATION: usize = 40_000;
const WIRE_CASES: u64 = 60;
const HOSTS: [&str; 2] = ["https://huggingface.co", "https://mirror.example.org"];
const LOCATIONS: [&str; 8] = [
    "/elsewhere",
    "https://mirror.example.org/x",
    "https://mirror.example.org",
    "https://mirror.example.org/a b",
    "https://mirror.example.org:99999/x",
    "https://",
    "https:///x",
    "//mirror.example.org/x",
];
const RANGES: [&str; 5] = ["bytes */9", "bytes 5", "5-9/10", "bytes x-9/10", "bytes -5/9"];
const HEADERS: [&str; 5] = ["Content-Length", "Content-Range", "Content-Encoding", "Location", "Transfer-Encoding"];

struct Doubted {
    server: Acceptor,
    client: Https,
    mistrust: Mistrust,
}

impl Doubted {
    fn address(&self) -> String {
        format!("https://{}/a", self.server.address)
    }
}

fn shown(papers: &Papers, blemish: Blemish) -> Tried<Doubted> {
    let server = secure_host(papers, |_| Vec::new())?;
    Ok(Doubted { server, client: client(papers)?, mistrust: Mistrust::Blemished(blemish) })
}

fn outdated() -> Tried<Doubted> {
    let server = Acceptor::start(|mut stream: TcpStream| {
        stream.write_all(&NO_TLS_1_2).unwrap_or_default();
        stream.shutdown(Shutdown::Write).unwrap_or_default();
        io::copy(&mut stream, &mut io::sink()).unwrap_or_default();
    })?;
    Ok(Doubted { server, client: client(&papers_for(LOCAL, 1))?, mistrust: Mistrust::Lapsed(Lapse::Outdated) })
}

fn doubted() -> Tried<Vec<Doubted>> {
    let expired = issued(&Subject { seed: 1, host: LOCAL, begins: 0, ends: 1 });
    let misnamed = issued(&Subject { seed: 1, host: "models.example.org", begins: 0, ends: FAR_AHEAD });
    Ok(vec![shown(&expired, Blemish::Expired)?, shown(&misnamed, Blemish::Misnamed)?, outdated()?])
}

#[test]
fn a_host_whose_certificate_or_tls_is_unfit_is_not_reached_and_the_cause_is_told() -> Tried<()> {
    for doubted in doubted()? {
        let found = unreached(&doubted.client, &doubted.address());
        let cause = doubted.mistrust.to_string();
        assert_eq!(found, Some(Unreached { hurdle: Hurdle::Greeting, host: doubted.server.address, cause }));
    }
    Ok(())
}

#[test]
fn a_host_reached_by_a_name_no_certificate_can_hold_is_not_blamed_on_the_network() -> Tried<()> {
    let listening = TcpListener::bind("[::1]:0")?;
    let host = format!("[::1%0]:{}", listening.local_addr()?.port());
    let found = unreached(&client(&papers_for(LOCAL, 1))?, &format!("https://{host}/a"));
    let cause = Mistrust::Unnamed(host.clone()).to_string();
    assert_eq!(found, Some(Unreached { hurdle: Hurdle::Greeting, host, cause }));
    Ok(())
}

#[test]
fn a_host_that_stalls_inside_the_tls_greeting_is_given_up_after_the_patience() -> Tried<()> {
    let latch = Arc::new(Latch::default());
    let held = Arc::clone(&latch);
    let server = Acceptor::start(move |stream: TcpStream| {
        held.closed_after(HELD);
        drop(stream);
    })?;
    let client = client(&papers_for(LOCAL, 1))?;
    let found = asked(&client, &format!("https://{}/a", server.address), 0, SHORT_PATIENCE);
    latch.release();
    let cause = "it did not answer in time".to_owned();
    assert_eq!(found.err(), Some(Unreached { hurdle: Hurdle::Greeting, host: server.address, cause }));
    Ok(())
}

fn refusal_over(client: Https, address: String) -> Tried<String> {
    let stock = stocked()?;
    let server = Meddled::over(&stock.depot, move |asked| {
        let first = asked.address.starts_with("https://huggingface.co/");
        let address = if first { address.as_str() } else { asked.address };
        Some(client.ask(&Download { address, ..*asked }))
    });
    Ok(stock.fetch(&server).err().ok_or("the package was fetched")?.to_string())
}

#[test]
fn a_host_that_is_reached_but_not_trusted_is_not_blamed_on_the_network() -> Tried<()> {
    let mut misled = Vec::new();
    for doubted in doubted()? {
        let address = doubted.address();
        let said = refusal_over(doubted.client, address)?;
        let told = [&doubted.mistrust.to_string(), BY_HAND, NETWORK_ADVICE].map(|words| said.matches(words).count());
        if told != [1, 1, 0] {
            misled.push(said);
        }
    }
    assert_eq!(misled, Vec::<String>::new());
    Ok(())
}

fn sent_on_to(location: &str) -> Tried<String> {
    let papers = papers_for(LOCAL, 1);
    let reply = format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n");
    let server = secure_host(&papers, move |_| reply.as_bytes().to_vec())?;
    refusal_over(client(&papers)?, format!("https://{}/a", server.address))
}

#[test]
fn control_characters_of_a_location_do_not_reach_the_text_a_person_reads() -> Tried<()> {
    let locations = ["http://example.org/\u{9b}2J\u{85}x", "https://\u{9b}2J.example.org:99999/x"];
    let said = locations.into_iter().map(sent_on_to).collect::<Tried<Vec<_>>>()?;
    let controls = said.iter().map(|text| text.chars().filter(|letter| letter.is_control()).collect::<String>());
    assert_eq!(controls.collect::<Vec<_>>(), ["", ""], "{said:?}");
    Ok(())
}

#[test]
fn a_location_of_any_length_is_told_in_a_bounded_sentence() -> Tried<()> {
    let long = "a".repeat(LONG_LOCATION);
    let locations = [format!("http://example.org/{long}"), format!("https://{long}.example.org:99999/x")];
    let said = locations.iter().map(|location| sent_on_to(location)).collect::<Tried<Vec<_>>>()?;
    let unbounded: Vec<usize> = said.iter().map(String::len).filter(|length| *length > LONGEST_SENTENCE).collect();
    assert_eq!(unbounded, Vec::<usize>::new());
    Ok(())
}

fn resumed_from(head: &str) -> usize {
    let range = head.lines().find_map(|line| line.strip_prefix("range: bytes="));
    range.and_then(|range| range.trim_end_matches('-').parse().ok()).unwrap_or(0)
}

fn honest(bytes: &[u8], from: usize) -> Vec<u8> {
    let rest = bytes.get(from..).unwrap_or_default();
    let total = bytes.len();
    let ranged = format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{total}", total.saturating_sub(1));
    let status = if from == 0 { "200 OK".to_owned() } else { ranged };
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", rest.len());
    [head.as_bytes(), rest].concat()
}

fn figure(random: &mut Seeded, near: &[usize]) -> String {
    let place = usize::try_from(random.below(6)).unwrap_or(0);
    if let Some(meant) = near.get(place) {
        return meant.to_string();
    }
    match random.below(3) {
        0 => random.below(400).to_string(),
        1 => random.draw().to_string(),
        _ => format!("{}{}", u64::MAX, random.below(10)),
    }
}

fn picked(random: &mut Seeded, forms: &[&str]) -> Vec<u8> {
    let place = usize::try_from(random.draw()).unwrap_or(0).checked_rem(forms.len()).unwrap_or(0);
    forms.get(place).copied().unwrap_or_default().into()
}

fn value(random: &mut Seeded, name: &str, near: &[usize]) -> Vec<u8> {
    if random.below(12) == 0 {
        return random.bytes(12);
    }
    let odd = random.below(2) == 0;
    match name {
        "Content-Length" => figure(random, near).into_bytes(),
        "Content-Range" if random.below(4) == 0 => picked(random, &RANGES),
        "Content-Range" => {
            let [first, last, total] = [near; 3].map(|near| figure(random, near));
            format!("bytes {first}-{last}/{total}").into_bytes()
        }
        "Content-Encoding" => (if odd { "identity" } else { "gzip" }).into(),
        "Location" => picked(random, &LOCATIONS),
        _ => b"chunked".to_vec(),
    }
}

fn twisted(random: &mut Seeded, bytes: &[u8], from: usize) -> Vec<u8> {
    let status = [200, 200, 206, 206, 206, 302, 302, 416];
    let drawn = usize::try_from(random.below(8)).unwrap_or(0);
    let status = status.get(drawn).copied().unwrap_or(200);
    let mut reply = format!("HTTP/1.1 {status} X\r\n").into_bytes();
    let total = bytes.len();
    let near = [from, total.saturating_sub(from), total];
    for name in HEADERS {
        let fitting = matches!((status, name), (206, "Content-Range") | (302, "Location"));
        if random.below(3) == 0 || (fitting && random.below(4) > 0) {
            reply.extend_from_slice(format!("{name}: ").as_bytes());
            reply.extend(value(random, name, &near));
            reply.extend_from_slice(b"\r\n");
        }
    }
    reply.extend_from_slice(b"\r\n");
    reply.extend_from_slice(bytes.get(from..).unwrap_or_default());
    let more = usize::from(random.below(2) == 0);
    reply.extend(random.bytes(more));
    reply
}

fn headed(random: &mut Seeded, bytes: &[u8], from: usize) -> Vec<u8> {
    if random.below(5) == 0 { honest(bytes, from) } else { twisted(random, bytes, from) }
}

fn damaged(random: &mut Seeded, bytes: &[u8], from: usize) -> Vec<u8> {
    let mut reply = honest(bytes, from);
    match random.below(3) {
        0 => {}
        1 => reply.truncate(usize::try_from(random.below(400)).unwrap_or(0)),
        _ => {
            let at = usize::try_from(random.below(90)).unwrap_or(0);
            let stray = random.bytes(1);
            reply.iter_mut().skip(at).zip(stray).for_each(|(byte, other)| *byte = other);
        }
    }
    reply
}

fn at_home(address: &str, home: &str) -> String {
    let within = |path: &&str| path.is_empty() || path.starts_with('/');
    let path = HOSTS.into_iter().find_map(|host| address.strip_prefix(host).filter(within));
    path.map_or_else(|| address.to_owned(), |path| format!("{home}{path}"))
}

type Answering = fn(&mut Seeded, &[u8], usize) -> Vec<u8>;

fn assert_withstood(drawn: Seeded, answering: Answering) -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let bytes = stock.depot.bytes(target.name)?;
    let papers = papers_for(LOCAL, 1);
    let random = Mutex::new(drawn);
    let server = secure_host(&papers, move |head| answering(&mut locked(&random), &bytes, resumed_from(head)))?;
    let client = client(&papers)?;
    let home = format!("https://{}", server.address);
    let base = stock.entry().address();
    let wanted = address_of(&stock, &target);
    let wired = Meddled::over(&stock.depot, move |asked| {
        let meant = asked.address == wanted || !asked.address.starts_with(&base);
        meant.then(|| client.ask(&Download { address: &at_home(asked.address, &home), ..*asked }))
    });
    let mut faults = Vec::new();
    let mut succeeded = 0_u64;
    for case in 0..WIRE_CASES {
        let judged = judged(&stock, &wired);
        succeeded = succeeded.saturating_add(u64::from(judged.succeeded));
        faults.extend(judged.faults.into_iter().map(|fault| format!("case {case}: {fault}")));
    }
    assert_eq!(faults, Vec::<String>::new());
    assert!(succeeded > 0 && succeeded < WIRE_CASES, "{succeeded} of {WIRE_CASES} cases succeeded");
    Ok(())
}

#[test]
fn hostile_answers_on_the_wire_are_cut_off_or_refused() -> Tried<()> {
    assert_withstood(Seeded::new(0x7769_7271), headed)
}

#[test]
fn answers_cut_short_or_changed_in_one_byte_on_the_wire_are_cut_off_or_refused() -> Tried<()> {
    assert_withstood(Seeded::new(0x7769_7266), damaged)
}
