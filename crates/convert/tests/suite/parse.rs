use std::io::Cursor;
use std::time::Duration;

use sift_convert::{ConvertFault, Readers, kind, serve, serve_by};
use sift_core::text::Kind;
use sift_proto::block::{MOST_BLOCK_BYTES, Piece};
use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::readout::Readout;
use sift_proto::stream::{receive, send};

use crate::Tested;

fn told(message: &Message) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let mut wire = Vec::new();
    send(&mut wire, message)?;
    Ok(wire)
}

#[test]
fn a_plain_kind_reads_under_its_extension_and_other_kinds_are_not_its() {
    assert_eq!(kind("note.log").map(|kind| (kind.name, kind.version)), Some(("plain".to_owned(), 1)));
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
        (ConvertFault::Late(Duration::from_millis(7)), true, "the convert worker did not answer within 7 ms"),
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
    };
    let mut from = Cursor::new(told(&request)?);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    let Some(Message::Failed { id, reason }) = receive(&mut answers)? else { return Err("a failure".into()) };
    assert_eq!(id, 2);
    assert_eq!(reason, "`note.txt` is not a kind the converter reads");
    Ok(())
}

#[test]
fn blocks_beyond_the_size_limit_are_refused_by_the_parser() -> Tested {
    let too_long = "x".repeat(usize::try_from(MOST_BLOCK_BYTES).unwrap_or(usize::MAX) + 1);
    let request = Message::Convert {
        call: Ticket { id: 3, urgent: false, budget_ms: 0 },
        name: "long.log".to_owned(),
        sent: Sent::Bytes(too_long.into_bytes()),
    };
    let mut from = Cursor::new(told(&request)?);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    let mut answers = Cursor::new(to);
    let Some(Message::Failed { id, reason }) = receive(&mut answers)? else { return Err("a failure".into()) };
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
    })?);
    let mut from = Cursor::new(wire);
    let mut to = Vec::new();
    serve(&mut from, &mut to)?;
    assert_eq!(to.len(), 0);
    let mut second_from = Cursor::new(told(&Message::Hello { version: 1, token: "x".to_owned() })?);
    let mut second_to = Vec::new();
    serve(&mut second_from, &mut second_to)?;
    let mut answers = Cursor::new(second_to);
    let Some(Message::Failed { id, reason }) = receive(&mut answers)? else { return Err("a failure".into()) };
    assert_eq!((id, reason.as_str()), (0, "only convert is answered"));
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

struct Brittle;

impl Readers for Brittle {
    fn read(&mut self, name: &str, _sent: &Sent) -> Result<Vec<Readout>, ConvertFault> {
        match name {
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
}

#[test]
fn a_reader_that_breaks_on_a_file_refuses_that_file_and_serves_the_next() -> Tested {
    let mut wire = Vec::new();
    for (id, name) in (1..).zip(["text.pdf", "owned.pdf", "mute.pdf", "good.txt"]) {
        let call = Ticket { id, urgent: false, budget_ms: 100 };
        wire.extend(told(&Message::Convert { call, name: name.to_owned(), sent: Sent::Bytes(Vec::new()) })?);
    }
    let (mut from, mut to) = (Cursor::new(wire), Vec::new());
    serve_by(&mut from, &mut to, &mut Brittle)?;
    let mut answers = Cursor::new(to);
    let mut told_back = Vec::new();
    while let Some(message) = receive(&mut answers)? {
        told_back.push(match message {
            Message::Failed { id, reason } => (id, reason),
            Message::Readouts { id, readouts } => (id, format!("{} read", readouts.len())),
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Encode { .. }
            | Message::Vectors { .. }
            | Message::Rank { .. }
            | Message::Scores { .. }
            | Message::Refused { .. }
            | Message::Convert { .. }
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
