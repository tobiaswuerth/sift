use std::io::{self, Cursor, ErrorKind, Write};
use std::time::Duration;

use sift_convert::{ConvertFault, Unfolding, finish, serve};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::readout::{Body, Readout};
use sift_proto::stream::send;
use sift_testkit::converter::readouts_of;

use crate::clock;
use crate::excel::{book, shown as sheet_shown};
use crate::mail_build::{attached, eml, forwarded, mixed};
use crate::msg_build::chained;
use crate::office::{Tested, answers_to, gathered, hear, read_sent};
use crate::tarred_kit::{gzip, plain};
use crate::zipped::{archive, listing, raw, refused};

const GONE: &str = "the worker is gone";

fn place(steps: &[u32]) -> InnerPlace {
    steps.iter().fold(InnerPlace::default(), |place, step| place.inner(*step))
}

fn after(steps: &[u32]) -> ReadTerms {
    ReadTerms { after: place(steps), unread: Vec::new() }
}

fn said(name: &str, bytes: Vec<u8>) -> Tested<Vec<String>> {
    let path = |answer| if let Message::Reading { path, .. } = answer { Some(path) } else { None };
    Ok(answers_to(name, Sent::Bytes(bytes), ReadTerms::default())?.into_iter().filter_map(path).collect())
}

fn read_under(name: &str, bytes: Vec<u8>, terms: ReadTerms) -> Tested<Vec<Readout>> {
    Ok(gathered(answers_to(name, Sent::Bytes(bytes), terms)?)?)
}

fn letter(parts: &[String]) -> Vec<u8> {
    mixed("cut", &[("Subject", "ferry")], "the ferry", parts)
}

fn shelves() -> Tested<Vec<u8>> {
    let inner = archive(&[("b.txt", b"Birch"), ("song.mp3", b"ID3")])?;
    archive(&[("a.txt", b"Alder"), ("inner.zip", &inner), ("song.mp3", b"ID3"), ("z.txt", b"Zelkova")])
}

#[test]
fn a_worker_says_which_inner_file_it_begins_and_when_it_is_back_in_the_file_that_holds_it() -> Tested<()> {
    let entries: [(&str, &[u8]); 3] = [("a.txt", b"Alder"), ("song.mp3", b"ID3"), ("z.txt", b"Zelkova")];
    let inner = letter(&[attached("b.txt", "text/plain", b"Birch")]);
    let mail = letter(&[attached("a.txt", "text/plain", b"Alder"), forwarded(Some("inner.eml"), &inner)]);
    let cases = [
        ("pack.zip", shelves()?, vec!["a.txt", "", "inner.zip", "inner.zip/b.txt", "inner.zip", "", "z.txt", ""]),
        ("pack.tar", plain(&entries), vec!["a.txt", "", "z.txt", ""]),
        ("pack.tar.gz", gzip(&plain(&entries)), vec!["a.txt", "", "z.txt", ""]),
        ("a.txt.gz", gzip(b"Alder"), vec!["a.txt", ""]),
        ("note.eml", mail, vec!["a.txt", "", "inner.eml", "inner.eml/b.txt", "inner.eml", ""]),
        ("note.msg", chained()?, vec!["a.msg", "a.msg/b.msg", "a.msg/b.msg/c.msg", "a.msg/b.msg", "a.msg", ""]),
    ];
    for (name, bytes, expected) in cases {
        assert_eq!(said(name, bytes)?, expected, "{name}");
    }
    Ok(())
}

#[test]
fn a_file_inside_is_told_as_soon_as_it_is_read_with_its_place_in_the_file() -> Tested<()> {
    let reading = |path: &str, steps: &[u32]| Message::Reading { id: 1, path: path.to_owned(), place: place(steps) };
    let part = |steps: &[u32], readout: Readout| Message::Part { id: 1, place: place(steps), readout };
    let expected = vec![
        part(&[], listing("", &["a.txt", "inner.zip", "song.mp3", "z.txt"])),
        reading("a.txt", &[1]),
        part(&[1], raw("a.txt", b"Alder")),
        reading("", &[]),
        reading("inner.zip", &[2]),
        part(&[2], listing("inner.zip", &["b.txt", "song.mp3"])),
        reading("inner.zip/b.txt", &[2, 1]),
        part(&[2, 1], raw("inner.zip/b.txt", b"Birch")),
        reading("inner.zip", &[2]),
        reading("", &[]),
        reading("z.txt", &[4]),
        part(&[4], raw("z.txt", b"Zelkova")),
        reading("", &[]),
        Message::Readouts { id: 1, readouts: Vec::new() },
    ];
    assert_eq!(answers_to("pack.zip", Sent::Bytes(shelves()?), ReadTerms::default())?, expected);
    Ok(())
}

#[test]
fn a_file_that_holds_no_other_is_read_without_a_word() -> Tested<()> {
    assert_eq!(said("a.html", b"<p>Alder</p>".to_vec())?, Vec::<String>::new());
    assert_eq!(said("a.eml", eml(&[("Subject", "ferry")], "the ferry"))?, Vec::<String>::new());
    Ok(())
}

struct Full {
    room: usize,
    writes: usize,
}

impl Write for Full {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes = self.writes.saturating_add(1);
        self.room = self.room.checked_sub(buf.len()).ok_or(ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_worker_whose_engine_is_gone_says_nothing_more_and_ends_with_the_reason() -> Tested<()> {
    let call = Ticket { id: 1, urgent: false, budget_ms: 0 };
    let pack = archive(&[("a.txt", b"Alder"), ("b.txt", b"Birch"), ("c.txt", b"Cedar")])?;
    let mut wire = Vec::new();
    let asked =
        Message::Convert { call, name: "pack.zip".to_owned(), sent: Sent::Bytes(pack), terms: ReadTerms::default() };
    send(&mut wire, &asked)?;
    let mut to = Full { room: 0, writes: 0 };
    let ended = serve(&mut Cursor::new(wire), &mut to).map_err(|error| error.kind());
    assert_eq!((ended, to.writes), (Err(ErrorKind::BrokenPipe), 1));
    Ok(())
}

struct NamedFile {
    name: &'static str,
    bytes: Vec<u8>,
}

fn holders() -> Tested<Vec<NamedFile>> {
    let shelf: [(&str, &[u8]); 2] = [("b.txt", b"Birch"), ("c.txt", b"Cedar")];
    let (packed, tarred) = (archive(&shelf)?, gzip(&plain(&shelf)));
    let entries: [(&str, &[u8]); 5] =
        [("a.txt", b"Alder"), ("in.zip", &packed), ("in.tgz", &tarred), ("song.mp3", b"ID3"), ("z.txt", b"Zelkova")];
    let inner = letter(&[attached("b.txt", "text/plain", b"Birch")]);
    let mail = letter(&[
        attached("a.txt", "text/plain", b"Alder"),
        forwarded(Some("inner.eml"), &inner),
        attached("z.txt", "text/plain", b"Zelkova"),
    ]);
    Ok(vec![
        NamedFile { name: "pack.zip", bytes: archive(&entries)? },
        NamedFile { name: "pack.tar", bytes: plain(&entries) },
        NamedFile { name: "pack.tar.gz", bytes: gzip(&plain(&entries)) },
        NamedFile { name: "a.txt.gz", bytes: gzip(b"Alder") },
        NamedFile { name: "note.eml", bytes: mail },
        NamedFile { name: "note.msg", bytes: chained()? },
    ])
}

fn lies_in(path: &str, holder: &str) -> bool {
    path.strip_prefix(holder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn assert_goes_on(file: &NamedFile, answers: &[Message], heard: usize) -> Tested<()> {
    let NamedFile { name, bytes } = file;
    let mut unfolding = Unfolding::default();
    for answer in answers.iter().take(heard).cloned() {
        hear(&mut unfolding, answer)?;
    }
    let fault = unfolding.stopped(ConvertFault::Ended(GONE.to_owned()));
    let blamed = if let ConvertFault::Inside { path, .. } = &fault { Some(path.clone()) } else { None };
    assert_eq!(unfolding.leaves_out(&fault), blamed.is_some());
    unfolding.begin(clock().as_ref(), Duration::ZERO);
    for answer in answers_to(name, Sent::Bytes(bytes.clone()), unfolding.terms().clone())? {
        hear(&mut unfolding, answer)?;
    }
    let read = readouts_of(unfolding);
    let gone: Vec<Readout> = read.iter().filter(|readout| readout.body == refused("", GONE).body).cloned().collect();
    let expected: Vec<Readout> = blamed.iter().map(|path| refused(path, GONE)).collect();
    assert_eq!(gone, expected, "{name} after {heard}");
    let beside = |readouts: Vec<Readout>| -> Vec<Readout> {
        let apart = |path: &str| blamed.as_ref().is_none_or(|blamed| !lies_in(path, blamed));
        readouts.into_iter().filter(|readout| apart(&readout.name)).collect()
    };
    assert_eq!(beside(read), beside(gathered(answers.to_vec())?), "{name} after {heard}");
    Ok(())
}

#[test]
fn a_read_that_ends_at_any_word_goes_on_there_and_loses_the_file_it_stood_at_alone() -> Tested<()> {
    for file in holders()? {
        let answers = answers_to(file.name, Sent::Bytes(file.bytes.clone()), ReadTerms::default())?;
        for heard in 0..answers.len() {
            assert_goes_on(&file, &answers, heard)?;
        }
    }
    Ok(())
}

#[test]
fn a_file_is_passed_over_by_its_place_and_not_by_its_name() -> Tested<()> {
    let twins = plain(&[("a.txt", b"Alder"), ("a.txt", b"Aspen")]);
    let own = listing("", &["a.txt", "a.txt"]);
    let read = |steps: &[u32]| read_under("pack.tar", twins.clone(), after(steps));
    assert_eq!(read(&[])?, [own.clone(), raw("a.txt", b"Alder"), raw("a.txt", b"Aspen")]);
    assert_eq!(read(&[1])?, [own.clone(), raw("a.txt", b"Aspen")]);
    assert_eq!(read(&[2])?, [own]);
    Ok(())
}

#[test]
fn a_family_that_is_off_is_not_opened_wherever_it_lies() -> Tested<()> {
    let inner = archive(&[("b.txt", b"Birch"), ("deep.html", b"<p>Damson</p>")])?;
    let entries: [(&str, &[u8]); 4] =
        [("bad.zip", b"no archive"), ("a.html", b"<p>Alder</p>"), ("in.zip", &inner), ("a.html.txt", b"Aspen")];
    let pack = plain(&entries);
    let names = |unread: &[&str]| -> Tested<Vec<String>> {
        let unread = unread.iter().map(|family| (*family).to_owned()).collect();
        let read = read_under("pack.tar", pack.clone(), ReadTerms { after: InnerPlace::default(), unread })?;
        Ok(read.into_iter().map(|readout| readout.name).collect())
    };
    assert_eq!(names(&[])?, ["", "bad.zip", "a.html", "in.zip", "in.zip/b.txt", "in.zip/deep.html", "a.html.txt"]);
    assert_eq!(names(&["html"])?, ["", "bad.zip", "in.zip", "in.zip/b.txt", "a.html.txt"]);
    assert_eq!(names(&["zip"])?, ["", "a.html", "a.html.txt"]);
    assert_eq!(names(&["html", "zip"])?, ["", "a.html.txt"]);
    Ok(())
}

#[test]
fn a_file_answered_with_anything_but_blocks_is_refused() {
    let ended = |body: Body| finish(&mut Unfolding::default(), vec![Readout { body, ..Readout::of(Vec::new()) }]);
    let odd = Err(ConvertFault::Refused("the convert worker answered something else than blocks".to_owned()));
    assert_eq!([ended(Body::Unread("later".to_owned())), ended(Body::Raw(Vec::new()))], [odd.clone(), odd]);
}

#[test]
fn the_reason_of_a_refusal_is_told_whole_up_to_1024_bytes() -> Tested<()> {
    let reason = |letters: usize| -> Tested<String> {
        let sheet = format!("<sheetData><row r=\"{}\"/></sheetData>", "x".repeat(letters));
        let pack = archive(&[("a.xlsx", &book(&[sheet_shown("Rows", &sheet)])?)])?;
        match read_sent("pack.zip", Sent::Bytes(pack))?.pop().map(|one| one.body) {
            Some(Body::Refused(reason)) => Ok(reason),
            other => Err(format!("a refusal: {other:?}").into()),
        }
    };
    let filling = 1_025_usize.saturating_sub(reason(1)?.len());
    let (whole, cut) = (reason(filling)?, reason(filling.saturating_add(1))?);
    assert_eq!((whole.len(), whole.ends_with('…'), cut.ends_with('…')), (1_024, false, true));
    Ok(())
}
