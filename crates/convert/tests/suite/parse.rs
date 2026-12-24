use std::io::Cursor;
use std::time::Duration;

use sift_convert::{ConvertFault, DrawAsked, GivePage, Readers, Tour, kind, serve, serve_by};
use sift_core::fields::FieldValue;
use sift_core::page::PageView;
use sift_core::text::Kind;
use sift_proto::block::{MOST_BLOCK_BYTES, Piece};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::page::PagesWanted;
use sift_proto::readout::{Body, MOST_READ_FIELDS, Readout};
use sift_proto::stream::{receive, send};

use crate::Tested;

const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";

fn told(message: &Message) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let mut wire = Vec::new();
    send(&mut wire, message)?;
    Ok(wire)
}

#[test]
fn a_plain_kind_reads_under_its_extension_and_other_kinds_are_not_its() {
    assert_eq!(kind("note.log").map(|kind| (kind.name, kind.version)), Some(("plain".to_owned(), 3)));
    assert_eq!(kind("NOTE.LOG").map(|kind| kind.name), Some("plain".to_owned()));
    assert_eq!(kind("note.txt"), None);
    assert_eq!(kind("note"), None);
}

#[test]
fn faults_describe_themselves_and_a_refusal_keeps_the_worker() {
    let faults = [
        (ConvertFault::Unreachable("u".to_owned()), false, "u"),
        (ConvertFault::Ended("e".to_owned()), true, "e"),
        (ConvertFault::Refused("r".to_owned()), false, "r"),
        (
            ConvertFault::Late(Duration::from_millis(7)),
            true,
            "the convert worker did not answer within 7 ms: it is ended",
        ),
    ];
    for (fault, ends, shown) in faults {
        assert_eq!((fault.ends_worker(), fault.to_string()), (ends, shown.to_owned()));
    }
}

#[test]
fn a_converted_plain_file_becomes_paragraphs_with_their_lines() -> Tested {
    let request = Message::Convert {
        call: Ticket { id: 4, urgent: false, budget_ms: 100 },
        name: "notes.LOG".to_owned(),
        sent: Sent::Bytes(b"first line\nsecond line\n\nanother paragraph\n".to_vec()),
        terms: ReadTerms::default(),
    };
    let mut from = Cursor::new(told(&request)?);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    let Some(Message::Readouts { id, readouts }) = receive(&mut answers)? else { return Err("readouts".into()) };
    assert_eq!(id, 4);
    let expected = vec![
        Piece { kind: Kind::Paragraph, text: "first line\nsecond line".to_owned(), place: None, marked: false },
        Piece { kind: Kind::Paragraph, text: "another paragraph".to_owned(), place: None, marked: false },
    ];
    assert_eq!(readouts, Readout::whole(expected));
    Ok(())
}

#[test]
fn a_kind_the_converter_does_not_read_answers_with_its_reason() -> Tested {
    let request = Message::Convert {
        call: Ticket { id: 2, urgent: false, budget_ms: 0 },
        name: "note.txt".to_owned(),
        sent: Sent::Bytes(b"not for the converter".to_vec()),
        terms: ReadTerms::default(),
    };
    let mut from = Cursor::new(told(&request)?);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    let Some(Message::Refused { id, reason }) = receive(&mut answers)? else { return Err("a failure".into()) };
    assert_eq!(id, 2);
    assert_eq!(reason, "`note.txt` is not a kind the converter reads");
    Ok(())
}

#[test]
fn blocks_beyond_the_size_limit_are_refused_by_the_parser() -> Tested {
    let too_long = "x".repeat(usize::try_from(MOST_BLOCK_BYTES).unwrap_or(usize::MAX) + 1);
    let request = Message::Convert {
        call: Ticket { id: 3, urgent: false, budget_ms: 0 },
        name: "long.html".to_owned(),
        sent: Sent::Bytes(format!("<table><tr><td>a<td>b<tr><td>c<td>{too_long}").into_bytes()),
        terms: ReadTerms::default(),
    };
    let mut from = Cursor::new(told(&request)?);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    let Some(Message::Refused { id, reason }) = receive(&mut answers)? else { return Err("a failure".into()) };
    assert_eq!(id, 3);
    assert!(reason.contains("beyond the size limit"), "{reason}");
    Ok(())
}

#[test]
fn another_message_is_refused_and_bye_ends_the_answers_before_what_follows() -> Tested {
    let mut wire = told(&Message::Bye)?;
    wire.extend(told(&Message::Convert {
        call: Ticket { id: 9, urgent: false, budget_ms: 0 },
        name: "never.log".to_owned(),
        sent: Sent::Bytes(b"ignored".to_vec()),
        terms: ReadTerms::default(),
    })?);
    let mut from = Cursor::new(wire);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    assert_eq!(to.len(), 0);
    let mut second_from = Cursor::new(told(&Message::Hello { version: 1, token: "x".to_owned(), allowance: None })?);
    let mut second_to = Vec::new();
    serve(&mut second_from, &mut second_to)?;
    let mut answers = Cursor::new(second_to);
    let Some(Message::Failed { id, reason }) = receive(&mut answers)? else { return Err("a failure".into()) };
    assert_eq!((id, reason.as_str()), (0, "only convert and draw are answered"));
    let mut empty = Cursor::new(Vec::new());
    let mut sink = Vec::new();
    serve(&mut empty, &mut sink)?;
    Ok(())
}

#[test]
fn converted_blocks_join_into_lines_skipping_empty_pieces() {
    let blocks = [
        Piece { kind: Kind::Heading(1), text: "Title\n\n".to_owned(), place: None, marked: false },
        Piece { kind: Kind::Paragraph, text: String::new(), place: None, marked: false },
        Piece { kind: Kind::Paragraph, text: "one\ntwo".to_owned(), place: None, marked: false },
        Piece { kind: Kind::Code, text: "code".to_owned(), place: None, marked: false },
    ];
    let converted = sift_convert::converted(&blocks);
    assert_eq!(converted.text(), "Title\n\none\ntwo\n\ncode");
    assert_eq!(converted.lines(), 6);
    let spans: Vec<(Kind, u32, u32)> =
        converted.blocks().iter().map(|block| (block.kind, block.first_line, block.last_line)).collect();
    assert_eq!(spans, [(Kind::Heading(1), 1, 1), (Kind::Paragraph, 3, 4), (Kind::Code, 6, 6)]);
}

#[test]
fn converted_blocks_keep_the_mark_of_a_model_read() {
    let blocks = [
        Piece { kind: Kind::Paragraph, text: "model text".to_owned(), place: None, marked: true },
        Piece { kind: Kind::Paragraph, text: "own text".to_owned(), place: None, marked: false },
    ];
    let converted = sift_convert::converted(&blocks);
    let marks: Vec<bool> = converted.blocks().iter().map(|block| block.marked).collect();
    assert_eq!(marks, [true, false]);
}

fn whole() -> InnerPlace {
    InnerPlace::default()
}

fn crowded(fields: u64) -> Readout {
    let fields = (0..fields).map(|number| FieldValue { name: number.to_string(), value: String::new() }).collect();
    Readout { name: "crowded.docx".to_owned(), fields, ..Readout::of(Vec::new()) }
}

#[test]
fn a_document_too_large_for_a_message_is_told_as_refused_and_the_rest_is_told() -> Tested {
    let asked = Message::Convert {
        call: Ticket { id: 4, urgent: false, budget_ms: 100 },
        name: "crowded.zip".to_owned(),
        sent: Sent::Bytes(Vec::new()),
        terms: ReadTerms::default(),
    };
    let mut to = Vec::new();
    serve_by(&mut Cursor::new(told(&asked)?), &mut to, &mut Brittle::default())?;
    let mut answers = Cursor::new(to);
    let refused = Readout { body: Body::Refused(OVERSIZE.to_owned()), ..crowded(0) };
    for expected in [
        Message::Part { id: 4, place: whole().inner(1), readout: crowded(MOST_READ_FIELDS) },
        Message::Part { id: 4, place: whole().inner(2), readout: refused },
        Message::Readouts { id: 4, readouts: Vec::new() },
    ] {
        assert_eq!(receive(&mut answers)?, Some(expected));
    }
    Ok(())
}

#[derive(Default)]
struct Brittle {
    broken_off: Vec<u32>,
}

impl Readers for Brittle {
    fn read(&mut self, name: &str, _sent: &Sent, tour: Tour<'_>) -> Result<Vec<Readout>, ConvertFault> {
        match name {
            "crowded.zip" => {
                for (step, fields) in [(1, MOST_READ_FIELDS), (2, MOST_READ_FIELDS + 1)] {
                    (tour.tell)(Message::Part { id: tour.id, place: whole().inner(step), readout: crowded(fields) });
                }
                Ok(Vec::new())
            }
            "text.pdf" => std::panic::resume_unwind(Box::new("page 3 is no page")),
            "owned.pdf" => std::panic::resume_unwind(Box::new(String::from("two answers"))),
            "mute.pdf" => std::panic::resume_unwind(Box::new(7_u32)),
            _ => Ok(Readout::whole(vec![Piece {
                kind: Kind::Paragraph,
                text: name.to_owned(),
                place: None,
                marked: false,
            }])),
        }
    }

    fn draw(&mut self, asked: DrawAsked<'_>, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
        let DrawAsked { name, wanted, alive, .. } = asked;
        for view in &wanted.pages {
            if name == "text.pdf" && view.page == 2 {
                std::panic::resume_unwind(Box::new("page 2 is no page"));
            }
            if give(view, Err(ConvertFault::Refused(name.to_owned()))).is_break() {
                self.broken_off.push(view.page);
                alive();
                break;
            }
        }
        Ok(())
    }
}

#[test]
fn a_long_reason_for_a_page_not_drawn_is_cut_to_1024_bytes() -> Tested {
    for (length, kept) in [(1024, "r".repeat(1024)), (1025, format!("{}…", "r".repeat(1021)))] {
        let asked = Message::Draw {
            call: Ticket { id: 1, urgent: false, budget_ms: 100 },
            name: "r".repeat(length),
            sent: Sent::Bytes(Vec::new()),
            wanted: PagesWanted { within: String::new(), pages: [1].map(PageView::whole).to_vec(), longest: 40 },
        };
        let mut to = Vec::new();
        serve_by(&mut Cursor::new(told(&asked)?), &mut to, &mut Brittle::default())?;
        let answer = receive(&mut Cursor::new(to))?;
        assert_eq!(answer, Some(Message::Undrawn { id: 1, number: 1, part: 0, reason: kept }));
    }
    Ok(())
}

#[test]
fn a_block_beyond_the_size_limit_that_a_reader_gives_all_the_same_is_refused() -> Tested {
    let longest = usize::try_from(MOST_BLOCK_BYTES).unwrap_or(usize::MAX);
    for (length, refused) in [(longest, false), (longest + 1, true)] {
        let asked = Message::Convert {
            call: Ticket { id: 5, urgent: false, budget_ms: 0 },
            name: "n".repeat(length),
            sent: Sent::Bytes(Vec::new()),
            terms: ReadTerms::default(),
        };
        let mut to = Vec::new();
        serve_by(&mut Cursor::new(told(&asked)?), &mut to, &mut Brittle::default())?;
        let expected = Message::Refused { id: 5, reason: OVERSIZE.to_owned() };
        assert_eq!(receive(&mut Cursor::new(to))? == Some(expected), refused, "{length}");
    }
    Ok(())
}

#[test]
fn a_refusal_that_quotes_its_file_at_length_is_cut_like_every_other_reason() -> Tested {
    let long = "n".repeat(100_000);
    for (name, page) in [
        ("long.docx", crate::office::word(&format!("<w:p><w:r><w:t>&{long};</w:t></w:r></w:p>"))?),
        ("long.zip", long.into_bytes()),
    ] {
        let asked = Message::Convert {
            call: Ticket { id: 2, urgent: false, budget_ms: 0 },
            name: name.to_owned(),
            sent: Sent::Bytes(page),
            terms: ReadTerms::default(),
        };
        let mut to = Vec::new();
        serve(&mut Cursor::new(told(&asked)?), &mut to)?;
        let Some(Message::Refused { id: 2, reason }) = receive(&mut Cursor::new(to))? else {
            return Err("a refusal".into());
        };
        assert!((1..=1024).contains(&reason.len()), "{name}: {} bytes", reason.len());
    }
    Ok(())
}

#[test]
fn a_reader_that_breaks_on_a_file_refuses_that_file_and_serves_the_next() -> Tested {
    let mut wire = Vec::new();
    for (id, name) in (1..).zip(["text.pdf", "owned.pdf", "mute.pdf", "good.txt"]) {
        let call = Ticket { id, urgent: false, budget_ms: 100 };
        wire.extend(told(&Message::Convert {
            call,
            name: name.to_owned(),
            sent: Sent::Bytes(Vec::new()),
            terms: ReadTerms::default(),
        })?);
    }
    let (mut from, mut to) = (Cursor::new(wire), Vec::new());
    serve_by(&mut from, &mut to, &mut Brittle::default())?;
    let mut answers = Cursor::new(to);
    let mut told_back = Vec::new();
    while let Some(message) = receive(&mut answers)? {
        told_back.push(match message {
            Message::Refused { id, reason } => (id, reason),
            Message::Readouts { id, readouts } => (id, format!("{} read", readouts.len())),
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Failed { .. }
            | Message::Encode { .. }
            | Message::Vectors { .. }
            | Message::Rank { .. }
            | Message::Reading { .. }
            | Message::Part { .. }
            | Message::Scores { .. }
            | Message::Convert { .. }
            | Message::Draw { .. }
            | Message::Drawn { .. }
            | Message::Undrawn { .. }
            | Message::Page(_)
            | Message::Bye => (0, "another message".to_owned()),
        });
    }
    let broke = "the reader broke on this file and left it out: the work broke off";
    let expected = vec![
        (1, format!("{broke}: page 3 is no page")),
        (2, format!("{broke}: two answers")),
        (3, format!("{broke}: it gave no reason")),
        (4, "1 read".to_owned()),
    ];
    assert_eq!(told_back, expected);
    Ok(())
}

fn draw(id: u64, name: &str) -> Message {
    let wanted = PagesWanted { within: String::new(), pages: [1, 2, 3].map(PageView::whole).to_vec(), longest: 9 };
    let call = Ticket { id, urgent: false, budget_ms: 100 };
    Message::Draw { call, name: name.to_owned(), sent: Sent::Bytes(Vec::new()), wanted }
}

#[test]
fn a_reader_that_breaks_on_a_page_ends_that_call_and_serves_the_next() -> Tested {
    let wire = [told(&draw(1, "text.pdf"))?, told(&draw(2, "good.pdf"))?].concat();
    let mut to = Vec::new();
    serve_by(&mut Cursor::new(wire), &mut to, &mut Brittle::default())?;
    let mut answers = Cursor::new(to);
    let mut told_back = Vec::new();
    while let Some(message) = receive(&mut answers)? {
        told_back.push(message);
    }
    let undrawn = |id, number, reason: &str| Message::Undrawn { id, number, part: 0, reason: reason.to_owned() };
    let broke = "the reader broke on this file and left it out: the work broke off: page 2 is no page";
    let expected = vec![
        undrawn(1, 1, "text.pdf"),
        Message::Refused { id: 1, reason: broke.to_owned() },
        undrawn(2, 1, "good.pdf"),
        undrawn(2, 2, "good.pdf"),
        undrawn(2, 3, "good.pdf"),
    ];
    assert_eq!(told_back, expected);
    Ok(())
}

pub(crate) struct Stuffed {
    pub(crate) writes: usize,
    pub(crate) refused: usize,
}

impl std::io::Write for Stuffed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.writes = self.writes.saturating_add(1);
        if self.writes == self.refused { Err(std::io::Error::other("the pipe is closed")) } else { Ok(buf.len()) }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_answer_that_cannot_be_sent_ends_the_drawing_and_the_serving() -> Tested {
    let mut from = Cursor::new(told(&draw(1, "good.pdf"))?);
    let mut to = Stuffed { writes: 0, refused: 4 };
    let mut readers = Brittle::default();
    let ended = serve_by(&mut from, &mut to, &mut readers).err().ok_or("an error")?;
    assert_eq!((ended.to_string().as_str(), to.writes), ("the pipe is closed", 4));
    assert_eq!(readers.broken_off, vec![2]);
    Ok(())
}
