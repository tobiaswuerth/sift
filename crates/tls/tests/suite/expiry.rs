use std::path::Path;
use std::time::Duration;

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use sift_core::num::far;
use sift_testkit::papers::{Subject, issued};
use sift_testkit::seeded::Seeded;
use sift_tls::expiry::{CertificateMoment, expiry, validity};
use sift_tls::identity::Sourced;
use sift_tls::mistrust::{Mistrust, NO_CERTIFICATE, UNDATED};

type Tried = Result<(), Box<dyn std::error::Error>>;

const SHORT_YEAR: u8 = 0x17;
const LONG_YEAR: u8 = 0x18;
const NOON: u64 = 43_200;
const LAST_SECOND: u64 = 253_402_300_799;
const MOMENTS: u64 = 400;
const CASES: u64 = 4_000;

fn shown(ends: u64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let papers = issued(&Subject { seed: 1, host: "sift.example", begins: 0, ends });
    Ok(CertificateDer::from_pem_slice(papers.certificate.as_bytes())?.to_vec())
}

fn ends(certificate: &[u8]) -> Option<CertificateMoment> {
    validity(certificate).map(|held| held.ends)
}

fn field(tag: u8, content: &[u8]) -> Vec<u8> {
    [vec![tag, u8::try_from(content.len()).unwrap_or(0)], content.to_vec()].concat()
}

fn dated(tag: u8, written: &str) -> Vec<u8> {
    let validity = [field(SHORT_YEAR, b"700101000000Z"), field(tag, written.as_bytes())].concat();
    let fields = [field(0x02, &[1]), field(0x30, &[]), field(0x30, &[]), field(0x30, &validity)].concat();
    field(0x30, &field(0x30, &fields))
}

fn told(tag: u8, written: &str) -> Option<(u64, String)> {
    ends(&dated(tag, written)).map(|expiry| (expiry.since_1970.as_secs(), expiry.written))
}

#[test]
fn the_end_of_a_certificate_is_read_in_both_forms_of_a_date() -> Tried {
    let papers = issued(&Subject { seed: 1, host: "sift.example", begins: 0, ends: 1_900_000_000 });
    let read = expiry(&Sourced { file: Path::new("door.pem"), bytes: papers.certificate.as_bytes() })?.ends;
    assert_eq!((read.since_1970.as_secs(), read.written.as_str()), (1_900_000_000, "2030-03-17 17:46:40 UTC"));
    let long = ends(&shown(4_102_444_800)?).ok_or("an end")?;
    assert_eq!((long.since_1970.as_secs(), long.written.as_str()), (4_102_444_800, "2100-01-01 00:00:00 UTC"));
    Ok(())
}

#[test]
fn the_calendar_holds_at_its_edges() {
    let read = |tag, written, seconds, shown: &str| {
        assert_eq!(told(tag, written), Some((seconds, shown.to_owned())), "{written}");
    };
    read(SHORT_YEAR, "700101000000Z", 0, "1970-01-01 00:00:00 UTC");
    read(SHORT_YEAR, "991231235959Z", 946_684_799, "1999-12-31 23:59:59 UTC");
    read(SHORT_YEAR, "000229120000Z", 951_782_400 + NOON, "2000-02-29 12:00:00 UTC");
    read(SHORT_YEAR, "240301000000Z", 1_709_251_200, "2024-03-01 00:00:00 UTC");
    read(SHORT_YEAR, "491231235959Z", 2_524_607_999, "2049-12-31 23:59:59 UTC");
    read(LONG_YEAR, "21000301000000Z", 4_107_542_400, "2100-03-01 00:00:00 UTC");
    read(LONG_YEAR, "99991231235959Z", LAST_SECOND, "9999-12-31 23:59:59 UTC");
}

#[test]
fn a_date_that_is_none_is_not_read() {
    let short = [
        "230229000000Z",
        "240230000000Z",
        "240001000000Z",
        "241301000000Z",
        "240100000000Z",
        "240132000000Z",
        "240431000000Z",
        "240101240000Z",
        "240101006000Z",
        "240101000060Z",
        "500101000000Z",
        "691231235959Z",
        "240101000000",
        "2401010000Z",
        "24010100000000Z",
        "24010100000Z",
        "2401010000+0Z",
        "24o101000000Z",
        "Z",
        "",
    ];
    for written in short {
        assert_eq!(told(SHORT_YEAR, written), None, "{written}");
    }
    for written in ["21000229000000Z", "240101000000Z", "00000101000000Z", "19691231235959Z", "2100022800000Z"] {
        assert_eq!(told(LONG_YEAR, written), None, "{written}");
    }
    assert_eq!(told(0x0c, "21000101000000Z"), None);
}

#[test]
fn a_part_under_another_tag_is_not_read() {
    let honest = dated(SHORT_YEAR, "300101000000Z");
    for part in [0, 2, 7, 9, 11] {
        let mut other = honest.clone();
        assert_eq!(other.splice(part..=part, [0x31]).collect::<Vec<_>>(), [0x30]);
        assert_eq!(ends(&other), None, "part {part}");
    }
}

#[test]
fn a_length_that_is_left_open_is_not_read() {
    let whole = |length: &[u8]| {
        let mut content = field(0x30, &dated(SHORT_YEAR, "300101000000Z").split_off(4));
        content.resize(128, 0);
        [&[0x30], length, content.as_slice()].concat()
    };
    assert_eq!(ends(&whole(&[0x81, 128])).map(|end| end.written).as_deref(), Some("2030-01-01 00:00:00 UTC"));
    let longest = ends(&whole(&[0x84, 0, 0, 0, 128])).map(|end| end.written);
    assert_eq!(longest.as_deref(), Some("2030-01-01 00:00:00 UTC"));
    assert_eq!([&[0x80][..], &[0x85, 0, 0, 0, 0, 128]].map(|length| ends(&whole(length))), [None, None]);
}

#[test]
fn a_file_without_a_certificate_and_one_whose_end_cannot_be_read_are_told_apart() {
    let file = Path::new("door.pem");
    let lacking = |text: &str| expiry(&Sourced { file, bytes: text.as_bytes() }).err();
    let unfit = |lack: &str| Some(Mistrust::Unfit { file: file.to_owned(), lack: lack.to_owned() });
    assert_eq!(lacking("no certificate"), unfit(NO_CERTIFICATE));
    assert_eq!(lacking("-----BEGIN CERTIFICATE-----\nMAA=\n-----END CERTIFICATE-----\n"), unfit(UNDATED));
}

#[test]
fn a_chain_ends_when_the_first_of_its_certificates_ends_wherever_that_one_stands() {
    let file = Path::new("door.pem");
    let lasting = issued(&Subject { seed: 1, host: "sift.example", begins: 0, ends: 1_900_000_000 }).certificate;
    let brief = issued(&Subject { seed: 2, host: "authority.example", begins: 0, ends: 1_800_000_000 }).certificate;
    let hollow = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let read = |text: String| expiry(&Sourced { file, bytes: text.as_bytes() }).map(|held| held.ends.written);
    let sooner = Ok(String::from("2027-01-15 08:00:00 UTC"));
    assert_eq!(read(format!("{lasting}{brief}")), sooner);
    assert_eq!(read(format!("{brief}{lasting}")), sooner);
    assert_eq!(read(format!("{lasting}{lasting}")), Ok(String::from("2030-03-17 17:46:40 UTC")));
    let unfit = Mistrust::Unfit { file: file.to_owned(), lack: UNDATED.to_owned() };
    assert_eq!(read(format!("{lasting}{hollow}")), Err(unfit));
}

#[test]
fn a_chain_begins_when_the_last_of_its_certificates_begins_wherever_that_one_stands() {
    let dated = |seed, begins| issued(&Subject { seed, host: "sift.example", begins, ends: 1_900_000_000 }).certificate;
    let (early, late) = (dated(1, 1_700_000_000), dated(2, 1_800_000_000));
    let read = |text: String| {
        let read = expiry(&Sourced { file: Path::new("door.pem"), bytes: text.as_bytes() });
        read.map(|held| (held.begins.since_1970.as_secs(), held.begins.written))
    };
    let later = Ok((1_800_000_000, "2027-01-15 08:00:00 UTC".to_owned()));
    assert_eq!(read(format!("{early}{late}")), later);
    assert_eq!(read(format!("{late}{early}")), later);
    assert_eq!(read(early), Ok((1_700_000_000, "2023-11-14 22:13:20 UTC".to_owned())));
}

#[test]
fn a_certificate_whose_beginning_is_no_date_is_not_read() {
    let mut honest = dated(SHORT_YEAR, "300101000000Z");
    let begins = honest.windows(6).position(|bytes| bytes == b"700101").unwrap_or_default();
    assert_eq!(validity(&honest).map(|held| held.begins.since_1970), Some(Duration::ZERO));
    honest.splice(begins..begins + 6, *b"701301");
    assert_eq!(validity(&honest), None);
}

#[test]
fn every_moment_a_certificate_is_made_with_is_read_back() -> Tried {
    let mut random = Seeded::new(0x656e_6473);
    for _ in 0..MOMENTS {
        let moment = random.below(LAST_SECOND);
        let read = ends(&shown(moment)?).map(|expiry| expiry.since_1970.as_secs());
        assert_eq!(read, Some(moment));
    }
    Ok(())
}

fn hostile(random: &mut Seeded, honest: &[u8]) -> Vec<u8> {
    let mut bytes = honest.to_vec();
    let place = far(random.below(u64::try_from(honest.len()).unwrap_or(1)));
    match random.below(4) {
        0 => bytes.truncate(place),
        1 => bytes.iter_mut().skip(place).take(1).for_each(|byte| *byte = !*byte),
        2 => {
            let length = [vec![0x84], vec![0xff; 4]].concat();
            bytes.splice(place..place, length);
        }
        _ => bytes = random.bytes(place),
    }
    bytes
}

#[test]
fn hostile_certificates_give_an_end_or_none() -> Tried {
    let honest = shown(1_900_000_000)?;
    let whole = honest.len();
    let read = (0..whole).filter(|cut| ends(honest.get(..*cut).unwrap_or_default()).is_some()).count();
    assert_eq!(read, 0, "a certificate that is cut off has no end");
    let mut random = Seeded::new(0x6365_7274);
    let (mut given, mut none) = (0_u64, 0_u64);
    for _ in 0..CASES {
        match ends(&hostile(&mut random, &honest)) {
            Some(expiry) => {
                assert!(expiry.since_1970.as_secs() <= LAST_SECOND, "{expiry:?}");
                given += 1;
            }
            None => none += 1,
        }
    }
    assert!(given > 0 && none > given, "{given} read, {none} refused");
    Ok(())
}
