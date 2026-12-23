use std::io::{self, Cursor, ErrorKind, Write};

use sift_convert::serve;
use sift_proto::message::{Message, Sent, SkippedFile, Ticket};
use sift_proto::stream::send;

use crate::mail_build::{attached, eml, forwarded, mixed};
use crate::msg_build::chained;
use crate::office::{Tested, answers_to, read_sent};
use crate::tarred_kit::{gzip, plain};
use crate::zipped::{archive, listing, raw, refused};

const STOPPED: &str = "the convert worker did not answer within 30 s: it is ended";

fn skipped(path: &str) -> SkippedFile {
    SkippedFile { path: path.to_owned(), reason: STOPPED.to_owned() }
}

fn said(name: &str, bytes: Vec<u8>, skipped: Vec<SkippedFile>) -> Tested<Vec<String>> {
    let mut answers = answers_to(name, Sent::Bytes(bytes), skipped)?;
    let last = answers.pop();
    if !matches!(last, Some(Message::Readouts { id: 1, .. })) {
        return Err(format!("the last answer: {last:?}").into());
    }
    let path = |answer| {
        let Message::Reading { id: 1, path } = answer else { return Err(format!("{answer:?}").into()) };
        Ok(path)
    };
    answers.into_iter().map(path).collect()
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
        assert_eq!(said(name, bytes, Vec::new())?, expected, "{name}");
    }
    Ok(())
}

#[test]
fn a_file_that_holds_no_other_is_read_without_a_word() -> Tested<()> {
    assert_eq!(said("a.html", b"<p>Alder</p>".to_vec(), Vec::new())?, Vec::<String>::new());
    assert_eq!(said("a.eml", eml(&[("Subject", "ferry")], "the ferry"), Vec::new())?, Vec::<String>::new());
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
    let asked = Message::Convert { call, name: "pack.zip".to_owned(), sent: Sent::Bytes(pack), skipped: Vec::new() };
    send(&mut wire, &asked)?;
    let mut to = Full { room: 0, writes: 0 };
    let ended = serve(&mut Cursor::new(wire), &mut to).map_err(|error| error.kind());
    assert_eq!((ended, to.writes), (Err(ErrorKind::BrokenPipe), 1));
    Ok(())
}

#[test]
fn files_left_out_are_refused_with_their_reason_and_everything_beside_them_is_read() -> Tested<()> {
    let whole = read_sent("pack.zip", Sent::Bytes(shelves()?))?;
    let expected = vec![
        listing("", &["a.txt", "inner.zip", "song.mp3", "z.txt"]),
        refused("a.txt", STOPPED),
        listing("inner.zip", &["b.txt", "song.mp3"]),
        refused("inner.zip/b.txt", STOPPED),
        raw("z.txt", b"Zelkova"),
    ];
    let left_out = |paths: &[&str]| -> Tested<Vec<Message>> {
        answers_to("pack.zip", Sent::Bytes(shelves()?), paths.iter().map(|path| skipped(path)).collect())
    };
    let told = left_out(&["a.txt", "inner.zip/b.txt"])?;
    assert_eq!(told.last(), Some(&Message::Readouts { id: 1, readouts: expected }));
    assert_eq!(told.len(), 5);
    let none = left_out(&["song.mp3", "b.txt", "absent.txt"])?;
    assert_eq!(none.last(), Some(&Message::Readouts { id: 1, readouts: whole }));
    Ok(())
}

#[test]
fn a_file_is_left_out_of_every_kind_of_holder() -> Tested<()> {
    let entries: [(&str, &[u8]); 2] = [("a.txt", b"Alder"), ("z.txt", b"Zelkova")];
    let mail = letter(&[attached("a.txt", "text/plain", b"Alder"), attached("z.txt", "text/plain", b"Zelkova")]);
    let holders = [
        ("pack.zip", archive(&entries)?),
        ("pack.tar", plain(&entries)),
        ("pack.tgz", gzip(&plain(&entries))),
        ("note.eml", mail),
    ];
    for (name, bytes) in holders {
        let told = answers_to(name, Sent::Bytes(bytes), vec![skipped("a.txt")])?;
        let Some(Message::Readouts { readouts, .. }) = told.last() else { return Err(name.into()) };
        assert_eq!(readouts.get(1..), Some([refused("a.txt", STOPPED), raw("z.txt", b"Zelkova")].as_slice()), "{name}");
    }
    for (name, bytes, path) in [("a.txt.gz", gzip(b"Alder"), "a.txt"), ("note.msg", chained()?, "a.msg")] {
        let told = answers_to(name, Sent::Bytes(bytes), vec![skipped(path)])?;
        let Some(Message::Readouts { readouts, .. }) = told.last() else { return Err(name.into()) };
        assert_eq!((told.len(), readouts.get(1..)), (1, Some([refused(path, STOPPED)].as_slice())), "{name}");
    }
    Ok(())
}
