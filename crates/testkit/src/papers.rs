use std::net::Ipv4Addr;

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
const INTEGER: u8 = 0x02;
const BIT_STRING: u8 = 0x03;
const OCTET_STRING: u8 = 0x04;
const OBJECT_ID: u8 = 0x06;
const TEXT: u8 = 0x0c;
const UTC_TIME: u8 = 0x17;
const GENERAL_TIME: u8 = 0x18;
const VERSION_THREE: u8 = 0xa0;
const EXTENSIONS: u8 = 0xa3;
const NAMED_HOST: u8 = 0x82;
const NAMED_ADDRESS: u8 = 0x87;
const ED25519: [u8; 3] = [0x2b, 0x65, 0x70];
const COMMON_NAME: [u8; 3] = [0x55, 0x04, 0x03];
const OTHER_NAMES: [u8; 3] = [0x55, 0x1d, 0x11];
const CONSTRAINTS: [u8; 3] = [0x55, 0x1d, 0x13];
const BOOLEAN: u8 = 0x01;
const TRUE: [u8; 1] = [0xff];
const KEY_FRONT: [u8; 16] =
    [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];
const SEED_BYTES: usize = 32;
const DAY_SECONDS: u64 = 86_400;
const PEM_LINE: usize = 64;
const BASE64_LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub struct Subject<'a> {
    pub seed: u8,
    pub host: &'a str,
    pub begins: u64,
    pub ends: u64,
}

#[derive(Default)]
pub struct Papers {
    pub certificate: String,
    pub key: String,
}

fn wrapped(tag: u8, content: &[u8]) -> Vec<u8> {
    let length = content.len().to_be_bytes();
    let digits: Vec<u8> = length.iter().copied().skip_while(|digit| *digit == 0).collect();
    let mut whole = vec![tag];
    if content.len() < 0x80 {
        whole.push(u8::try_from(content.len()).unwrap_or(0));
    } else {
        whole.push(0x80_u8.saturating_add(u8::try_from(digits.len()).unwrap_or(0)));
        whole.extend(digits);
    }
    whole.extend_from_slice(content);
    whole
}

fn sequence(parts: &[Vec<u8>]) -> Vec<u8> {
    wrapped(SEQUENCE, &parts.concat())
}

fn civil(moment: u64) -> [u64; 6] {
    let (days, within) = (moment / DAY_SECONDS, moment % DAY_SECONDS);
    let shifted = days.saturating_add(719_468);
    let (era, day_of_era) = (shifted / 146_097, shifted % 146_097);
    let leaps = (day_of_era / 1460).saturating_add(day_of_era / 146_096).saturating_sub(day_of_era / 36_524);
    let year_of_era = day_of_era.saturating_sub(leaps) / 365;
    let before = year_of_era.saturating_mul(365).saturating_add(year_of_era / 4).saturating_sub(year_of_era / 100);
    let day_of_year = day_of_era.saturating_sub(before);
    let place = day_of_year.saturating_mul(5).saturating_add(2) / 153;
    let day = day_of_year.saturating_sub(place.saturating_mul(153).saturating_add(2) / 5).saturating_add(1);
    let month = if place < 10 { place.saturating_add(3) } else { place.saturating_sub(9) };
    let year = era.saturating_mul(400).saturating_add(year_of_era).saturating_add(u64::from(month <= 2));
    [year, month, day, within / 3600, within / 60 % 60, within % 60]
}

fn timed(moment: u64) -> Vec<u8> {
    let [year, month, day, hour, minute, second] = civil(moment);
    let rest = format!("{month:02}{day:02}{hour:02}{minute:02}{second:02}Z");
    if (1950..2050).contains(&year) {
        wrapped(UTC_TIME, format!("{:02}{rest}", year % 100).as_bytes())
    } else {
        wrapped(GENERAL_TIME, format!("{year:04}{rest}").as_bytes())
    }
}

fn named(host: &str) -> Vec<u8> {
    let inner = [wrapped(OBJECT_ID, &COMMON_NAME), wrapped(TEXT, host.as_bytes())];
    sequence(&[wrapped(SET, &sequence(&inner))])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Office {
    Server,
    Authority,
}

fn extended(host: &str, office: Office) -> Vec<u8> {
    let entry = host.parse::<Ipv4Addr>().map_or_else(
        |_named| wrapped(NAMED_HOST, host.as_bytes()),
        |address| wrapped(NAMED_ADDRESS, &address.octets()),
    );
    let reachable = sequence(&[wrapped(OBJECT_ID, &OTHER_NAMES), wrapped(OCTET_STRING, &sequence(&[entry]))]);
    let issuing = sequence(&[
        wrapped(OBJECT_ID, &CONSTRAINTS),
        wrapped(BOOLEAN, &TRUE),
        wrapped(OCTET_STRING, &sequence(&[wrapped(BOOLEAN, &TRUE)])),
    ]);
    let extensions = if office == Office::Authority { vec![reachable, issuing] } else { vec![reachable] };
    wrapped(EXTENSIONS, &sequence(&extensions))
}

fn based(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let padded: Vec<u32> = chunk.iter().map(|byte| u32::from(*byte)).chain([0, 0]).take(3).collect();
        let joined = padded.iter().fold(0_u32, |sum, byte| (sum << 8) | byte);
        for place in 0..4_u32 {
            let shift = 18_u32.saturating_sub(place.saturating_mul(6));
            let letter =
                BASE64_LETTERS.get(usize::try_from((joined >> shift) & 63).unwrap_or(0)).copied().unwrap_or(b'A');
            let shown = usize::try_from(place).unwrap_or(0) <= chunk.len();
            text.push(if shown { char::from(letter) } else { '=' });
        }
    }
    text
}

fn armoured(label: &str, bytes: &[u8]) -> String {
    let body = based(bytes);
    let lines: Vec<&str> = body.as_bytes().chunks(PEM_LINE).filter_map(|line| std::str::from_utf8(line).ok()).collect();
    format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", lines.join("\n"))
}

fn signed(subject: &Subject<'_>, pair: &Ed25519KeyPair, office: Office) -> Papers {
    let seed = [subject.seed; SEED_BYTES];
    let scheme = sequence(&[wrapped(OBJECT_ID, &ED25519)]);
    let public = [&[0_u8], pair.public_key().as_ref()].concat();
    let body = sequence(&[
        wrapped(VERSION_THREE, &wrapped(INTEGER, &[2])),
        wrapped(INTEGER, &[(subject.seed % 127).saturating_add(1)]),
        scheme.clone(),
        named(subject.host),
        sequence(&[timed(subject.begins), timed(subject.ends)]),
        named(subject.host),
        sequence(&[scheme.clone(), wrapped(BIT_STRING, &public)]),
        extended(subject.host, office),
    ]);
    let signature = [&[0_u8], pair.sign(&body).as_ref()].concat();
    let certificate = sequence(&[body, scheme, wrapped(BIT_STRING, &signature)]);
    let key = [KEY_FRONT.as_slice(), seed.as_slice()].concat();
    Papers { certificate: armoured("CERTIFICATE", &certificate), key: armoured("PRIVATE KEY", &key) }
}

#[must_use]
pub fn issued(subject: &Subject<'_>) -> Papers {
    let seed = [subject.seed; SEED_BYTES];
    Ed25519KeyPair::from_seed_unchecked(&seed).map_or_default(|pair| signed(subject, &pair, Office::Server))
}

#[must_use]
pub fn authority(subject: &Subject<'_>) -> Papers {
    let seed = [subject.seed; SEED_BYTES];
    Ed25519KeyPair::from_seed_unchecked(&seed).map_or_default(|pair| signed(subject, &pair, Office::Authority))
}
