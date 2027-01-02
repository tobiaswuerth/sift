use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{ANSWER_QUEUE, Allotment, ConvertFault, Converter, ConverterKind, Departure, Process};
use sift_core::text::Kind;
use sift_core::wire::Writer;
use sift_proto::block::{MOST_BLOCKS, Piece};
use sift_proto::converting::{Message, Ticket};
use sift_proto::readout::Readout;
use sift_proto::stream::receive;
use sift_sched::pool::Task;
use sift_testkit::converter::read_whole;
use sift_testkit::latch::Latch;

use crate::{PATIENCE, Tested, answer, clock, drain, finished, framed, server};

pub(crate) fn asked(from: &mut dyn Read) -> Result<Ticket, String> {
    match receive(from).map_err(|error| error.to_string())? {
        Some(Message::Convert { call, .. }) => Ok(call),
        other => Err(format!("an unexpected call: {other:?}")),
    }
}

#[test]
fn the_answer_queue_holds_at_most_the_stated_number_of_answers() {
    assert_eq!(ANSWER_QUEUE, 16);
}

#[test]
fn a_convert_call_answers_with_blocks_and_dropping_closes_the_program() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let call = asked(from)?;
            let blocks =
                vec![Piece { kind: Kind::Paragraph, text: "first\nsecond".to_owned(), place: None, marked: false }];
            answer(to, &Message::Readouts { id: call.id, readouts: Readout::whole(blocks) })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let blocks = read_whole(&worker, "note.log", b"first\nsecond".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(
        blocks,
        Readout::whole(vec![Piece {
            kind: Kind::Paragraph,
            text: "first\nsecond".to_owned(),
            place: None,
            marked: false
        }])
    );
    assert_eq!(worker.kind("note.log"), Some(ConverterKind { name: "plain".to_owned(), version: 4, nests: false }));
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(running)
}

#[test]
fn a_refused_file_and_one_that_cannot_be_read_just_now_keep_the_worker_for_the_next_file() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let first = asked(from)?;
            answer(to, &Message::Refused { id: first.id, reason: "damaged file".to_owned() })?;
            let second = asked(from)?;
            answer(to, &Message::Failed { id: second.id, reason: "cannot be read: access is denied".to_owned() })?;
            let third = asked(from)?;
            answer(to, &Message::Readouts { id: third.id, readouts: Vec::new() })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let refusal = read_whole(&worker, "bad.log", Vec::new()).err().ok_or("a refusal")?;
    assert_eq!(refusal, ConvertFault::Refused("damaged file".to_owned()));
    let passing = read_whole(&worker, "held.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(passing, ConvertFault::Changed("cannot be read: access is denied".to_owned()));
    assert_eq!(worker.broken(), None);
    assert_eq!(read_whole(&worker, "good.log", Vec::new()).map_err(|error| error.to_string())?, []);
    drop(worker);
    finished(running)
}

#[test]
fn a_garbage_answer_breaks_the_worker_and_says_so() -> Tested {
    let (worker, running) = server(
        |from, _to| {
            let call = asked(from)?;
            let _ = call;
            Ok(())
        },
        PATIENCE,
    )?;
    let fault = read_whole(&worker, "broken.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(fault.to_string(), "the convert worker ended without an answer: run it by hand to see why");
    assert_eq!(worker.broken().map(|broken| broken.to_string()), Some(fault.to_string()));
    let again = read_whole(&worker, "again.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(again.to_string(), "the convert worker ended without an answer: run it by hand to see why");
    drop(worker);
    finished(running)
}

#[test]
fn a_hanging_worker_is_ended_after_the_deadline_and_a_late_answer_is_ignored() -> Tested {
    let gate = Arc::new(Latch::default());
    let held = Arc::clone(&gate);
    let (worker, running) = server(
        move |from, to| {
            let call = asked(from)?;
            held.closed_after(PATIENCE);
            drop(crate::answer(to, &Message::Readouts { id: call.id, readouts: Readout::whole(Vec::new()) }));
            drain(from)
        },
        Duration::from_millis(80),
    )?;
    let fault = read_whole(&worker, "slow.log", Vec::new()).err().ok_or("a timeout")?;
    assert_eq!(fault.to_string(), "the convert worker did not answer within 80 ms: it is ended");
    gate.release();
    drop(worker);
    finished(running)
}

#[test]
fn a_damaged_or_gigabyte_answer_breaks_the_worker() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let _call = asked(from)?;
            let body = vec![99_u8];
            write_all(to, &framed_with_wrong_sum(&body))?;
            drain(from)
        },
        PATIENCE,
    )?;
    let garbage_fault = read_whole(&worker, "garbage.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(garbage_fault.to_string(), "a message arrived damaged");
    drop(worker);
    finished(running)?;
    let (huge_worker, huge_running) = server(
        |from, to| {
            let _call = asked(from)?;
            let header = [1_u64 << 30, 0_u64];
            let bytes: Vec<u8> = header.into_iter().flat_map(u64::to_le_bytes).collect();
            write_all(to, &bytes)?;
            drain(from)
        },
        PATIENCE,
    )?;
    let huge_fault = read_whole(&huge_worker, "huge.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(huge_fault.to_string(), "a message larger than 256 MiB was announced");
    drop(huge_worker);
    finished(huge_running)
}

#[test]
fn a_blocks_answer_over_the_block_count_bound_breaks_the_worker() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let call = asked(from)?;
            let mut body = Writer::default();
            body.byte(10);
            body.number(call.id);
            body.number(MOST_BLOCKS.saturating_add(1));
            write_all(to, &framed(&body.finish()))?;
            drain(from)
        },
        PATIENCE,
    )?;
    let fault = read_whole(&worker, "many.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(fault.to_string(), "a message arrived damaged: the bytes end early or hold a value out of range");
    drop(worker);
    finished(running)
}

#[test]
fn an_answer_of_another_kind_or_without_a_call_breaks_the_worker() -> Tested {
    let (odd_worker, odd_running) = server(
        |from, to| {
            let call = asked(from)?;
            answer(to, &Message::Undrawn { id: call.id, number: 1, part: 0, reason: "no page".to_owned() })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let odd_fault = read_whole(&odd_worker, "odd.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(odd_fault.to_string(), "the convert worker answered something else than blocks");
    drop(odd_worker);
    finished(odd_running)?;
    let (unasked_worker, unasked_running) = server(
        |from, to| {
            let _call = asked(from)?;
            answer(to, &Message::Readouts { id: 999, readouts: Readout::whole(Vec::new()) })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let unasked_fault = read_whole(&unasked_worker, "unasked.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(
        unasked_fault.to_string(),
        "the convert worker answered a call it was not asked: run the same sift on both ends"
    );
    drop(unasked_worker);
    finished(unasked_running)?;
    let (unsolicited_worker, unsolicited_running) = server(
        |from, to| {
            let _call = asked(from)?;
            answer(to, &Message::Failed { id: 0, reason: "not a call".to_owned() })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let unsolicited_fault = read_whole(&unsolicited_worker, "unsolicited.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(unsolicited_fault.to_string(), "not a call");
    drop(unsolicited_worker);
    finished(unsolicited_running)
}

#[test]
fn a_send_that_fails_breaks_the_link_with_its_cause() -> Tested {
    struct Failing;
    impl Write for Failing {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("the pipe broke"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let (reader, writer) = io::pipe()?;
    let worker =
        Process::paired(Box::new(Failing), Box::new(reader), PATIENCE, clock()).map_err(|fault| fault.to_string())?;
    let fault = read_whole(&worker, "note.log", Vec::new()).err().ok_or("a fault")?;
    assert_eq!(fault.to_string(), "the convert worker could not be told: the pipe broke");
    drop(worker);
    drop(writer);
    Ok(())
}

#[test]
fn a_thread_that_cannot_start_is_reported_and_the_child_is_stopped() -> Tested {
    let refused =
        |_name: String, _work: Task| -> io::Result<()> { Err(io::Error::other("the test refused the reader thread")) };
    let (reader, writer) = io::pipe()?;
    let failed = Process::paired_with(Box::new(Vec::new()), Box::new(reader), PATIENCE, clock(), &refused)
        .err()
        .ok_or("a fault")?
        .to_string();
    assert_eq!(failed, "no thread could be started: the test refused the reader thread");
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let started = Process::started_with(program, PATIENCE, None, clock(), &refused).err().ok_or("a fault")?.to_string();
    assert_eq!(started, "no thread could be started: the test refused the reader thread");
    drop(writer);
    Ok(())
}

#[test]
fn a_program_that_does_not_exist_is_unreachable_and_names_it() {
    let message = Process::start(std::path::Path::new("no-such-sift-convert"), PATIENCE, None, clock())
        .err()
        .map_or_default(|fault| fault.to_string());
    assert!(message.contains("no-such-sift-convert") && message.contains("could not be reached"), "{message}");
}

#[test]
fn the_real_program_converts_a_log_file_through_the_standard_streams() -> Tested {
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(64 << 20), clock()).map_err(|fault| fault.to_string())?;
    let blocks =
        read_whole(&worker, "real.log", b"alpha beta\nsecond line\n".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(
        blocks,
        Readout::whole(vec![Piece {
            kind: Kind::Paragraph,
            text: "alpha beta\nsecond line".to_owned(),
            place: None,
            marked: false
        }])
    );
    drop(worker);
    Ok(())
}

#[test]
fn a_worker_that_is_closed_is_told_to_leave_and_ends_by_itself_with_success() -> Tested {
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(64 << 20), clock()).map_err(|fault| fault.to_string())?;
    assert_eq!(worker.close(), Some(Departure::Left));
    Ok(())
}

#[test]
fn a_worker_that_is_late_is_stopped_at_once_and_given_no_time_to_leave() -> Tested {
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, Duration::ZERO, Some(64 << 20), clock()).map_err(|fault| fault.to_string())?;
    let fault = read_whole(&worker, "late.log", b"alpha\n".to_vec()).err();
    assert_eq!(fault, Some(ConvertFault::Late(Duration::ZERO)));
    assert_eq!(worker.close(), Some(Departure::Stopped));
    Ok(())
}

#[test]
fn a_worker_is_allotted_the_cap_it_was_started_with_and_without_one_all_there_is() -> Tested {
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    for (cap, memory) in [(Some(64 << 20), 64 << 20), (None, u64::MAX)] {
        let worker = Process::start(program, PATIENCE, cap, clock()).map_err(|fault| fault.to_string())?;
        assert_eq!(worker.allotment(), Allotment { memory, patience: PATIENCE });
    }
    Ok(())
}

#[test]
fn the_program_ends_cleanly_on_an_empty_input() -> Tested {
    use std::process::{Command, Stdio};
    let output = Command::new(env!("CARGO_BIN_EXE_sift-convert"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    assert!(output.status.success());
    assert_eq!(output.stderr.len(), 0);
    Ok(())
}

#[test]
fn the_program_reports_a_damaged_input_and_fails() -> Tested {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_sift-convert"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let Some(mut stdin) = child.stdin.take() else { return Err("stdin".into()) };
    stdin.write_all(&[0xff; 16])?;
    drop(stdin);
    let output = child.wait_with_output()?;
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(said, "sift-convert: a message larger than 256 MiB was announced\n");
    Ok(())
}

fn write_all(to: &mut dyn Write, bytes: &[u8]) -> Tested {
    Ok(to.write_all(bytes)?)
}

fn framed_with_wrong_sum(body: &[u8]) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap_or(u64::MAX);
    let wrong = sift_core::hash::checksum(body) ^ 1;
    let header = [length.to_le_bytes(), wrong.to_le_bytes()].concat();
    [header, body.to_vec()].concat()
}
