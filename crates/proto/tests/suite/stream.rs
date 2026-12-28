use std::io::{self, ErrorKind, Write};

use sift_core::hash::checksum;
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::ReadTerms;
use sift_proto::stream::{MOST_MESSAGE, receive, receive_within, send};
use sift_proto::wired::Wired;
use sift_proto::worker::WorkerOrder;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn framed(body: &[u8], sum: u64) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap_or(u64::MAX);
    [length.to_le_bytes().as_slice(), sum.to_le_bytes().as_slice(), body].concat()
}

fn sample() -> Message {
    Message::Convert {
        call: Ticket { id: 4, urgent: true, budget_ms: 9 },
        name: "note.log".to_owned(),
        sent: Sent::Bytes(vec![1, 2, 3]),
        terms: ReadTerms::default(),
    }
}

fn sent(message: &Message) -> Result<Vec<u8>, io::Error> {
    let mut wire = Vec::new();
    send(&mut wire, message)?;
    Ok(wire)
}

fn failure(wire: &[u8]) -> Result<io::Error, Box<dyn std::error::Error>> {
    let mut from = wire;
    match receive::<Message>(&mut from) {
        Err(error) => Ok(error),
        Ok(_) => Err("the stream was accepted".into()),
    }
}

struct Refusing {
    flushes: bool,
}

impl Write for Refusing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.flushes { Ok(buf.len()) } else { Err(io::Error::new(ErrorKind::BrokenPipe, "closed")) }
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(ErrorKind::BrokenPipe, "not flushed"))
    }
}

#[test]
fn messages_sent_over_a_stream_arrive_in_order_and_a_clean_end_gives_none() -> Tested {
    let messages = [sample(), Message::Bye, Message::Failed { id: 1, reason: "nope".to_owned() }];
    let mut wire = Vec::new();
    for message in &messages {
        send(&mut wire, message)?;
    }
    let mut from = wire.as_slice();
    for message in &messages {
        assert_eq!(receive(&mut from)?.as_ref(), Some(message));
    }
    assert_eq!(receive::<Message>(&mut from)?, None);
    assert_eq!(receive::<Message>(&mut from)?, None);
    Ok(())
}

#[test]
fn an_empty_stream_ends_cleanly() -> Tested {
    let mut from: &[u8] = &[];
    assert_eq!(receive::<Message>(&mut from)?, None);
    Ok(())
}

#[test]
fn a_head_cut_off_anywhere_is_an_error_and_not_a_clean_end() -> Tested {
    let wire = sent(&sample())?;
    for cut in 1..16 {
        let error = failure(wire.get(..cut).unwrap_or_default())?;
        assert_eq!(error.kind(), ErrorKind::UnexpectedEof, "cut at {cut}");
        assert!(error.to_string().contains("cut off"));
    }
    Ok(())
}

#[test]
fn a_body_cut_off_anywhere_is_an_error() -> Tested {
    let wire = sent(&sample())?;
    for cut in 16..wire.len() {
        let error = failure(wire.get(..cut).unwrap_or_default())?;
        assert_eq!(error.kind(), ErrorKind::UnexpectedEof, "cut at {cut}");
    }
    Ok(())
}

#[test]
fn an_announced_length_over_the_limit_is_refused_before_reading_it() -> Tested {
    for length in [MOST_MESSAGE + 1, u64::MAX] {
        let wire = [length.to_le_bytes().as_slice(), &[0; 8]].concat();
        let error = failure(&wire)?;
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.to_string().contains("256 MiB"));
    }
    Ok(())
}

#[test]
fn a_damaged_body_or_checksum_is_an_error() -> Tested {
    let wire = sent(&sample())?;
    for place in 8..wire.len() {
        let mut broken = wire.clone();
        if let Some(byte) = broken.get_mut(place) {
            *byte ^= 0x01;
        }
        let error = failure(&broken)?;
        assert_eq!(error.kind(), ErrorKind::InvalidData, "byte {place}");
        assert!(error.to_string().contains("damaged"));
    }
    Ok(())
}

#[test]
fn a_body_that_is_no_message_is_an_error_even_with_the_right_checksum() -> Tested {
    for body in [vec![0_u8], vec![99, 1, 2], Message::Bye.encode().into_iter().chain([0]).collect::<Vec<u8>>()] {
        let error = failure(&framed(&body, checksum(&body)))?;
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    }
    Ok(())
}

#[test]
fn a_whole_frame_with_a_fitting_checksum_is_received() -> Tested {
    let body = sample().encode();
    let mut from = framed(&body, checksum(&body));
    assert_eq!(receive(&mut from.as_slice())?, Some(sample()));
    from.push(0);
    let mut rest = from.as_slice();
    assert_eq!(receive(&mut rest)?, Some(sample()));
    assert_eq!(failure(rest)?.kind(), ErrorKind::UnexpectedEof);
    Ok(())
}

#[test]
fn a_writer_that_fails_makes_the_send_fail() {
    let writing = send(&mut Refusing { flushes: false }, &sample());
    assert_eq!(writing.err().as_ref().map(io::Error::kind), Some(ErrorKind::BrokenPipe));
    let flushing = send(&mut Refusing { flushes: true }, &sample());
    assert_eq!(flushing.err().map(|error| error.to_string()), Some("not flushed".to_owned()));
}

struct Lying;

impl io::Read for Lying {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(buf.len().saturating_add(1))
    }
}

#[test]
fn a_reader_claiming_more_bytes_than_it_was_given_is_refused() {
    let error = receive::<Message>(&mut Lying).err().map(|error| (error.kind(), error.to_string()));
    assert_eq!(error, Some((ErrorKind::InvalidData, "a reader reported more bytes than it was given".to_owned())));
}

#[test]
fn a_body_that_is_no_message_names_the_cause() -> Tested {
    let body = [99_u8];
    let error = failure(&framed(&body, checksum(&body)))?;
    assert_eq!(error.to_string(), "a message arrived damaged: the bytes end early or hold a value out of range");
    Ok(())
}

struct Interrupting {
    wire: Vec<u8>,
    at: usize,
    interrupted: bool,
}

impl io::Read for Interrupting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.interrupted && self.at == 4 {
            self.interrupted = true;
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        let left = self.wire.get(self.at..).unwrap_or_default();
        let count = left.len().min(buf.len()).min(4);
        buf.iter_mut().zip(left.iter().take(count)).for_each(|(slot, byte)| *slot = *byte);
        self.at = self.at.saturating_add(count);
        Ok(count)
    }
}

#[test]
fn a_read_interrupted_inside_a_frame_is_taken_up_again() -> Tested {
    let mut from = Interrupting { wire: sent(&sample())?, at: 0, interrupted: false };
    let received = receive(&mut from)?;
    assert_eq!((received, from.interrupted), (Some(sample()), true));
    Ok(())
}

#[test]
fn a_message_larger_than_the_limit_is_refused_before_anything_is_written() {
    let large = Message::Failed { id: 1, reason: "x".repeat(usize::try_from(MOST_MESSAGE).unwrap_or(usize::MAX)) };
    let mut wire = Vec::new();
    let refused = send(&mut wire, &large).err().map(|error| error.kind());
    assert_eq!((refused, wire.len()), (Some(ErrorKind::InvalidInput), 0));
}

#[test]
fn a_message_of_exactly_the_limit_is_sent() -> Tested {
    let most = usize::try_from(MOST_MESSAGE)?;
    let frame = 6;
    let exact = Message::Failed { id: 1, reason: "x".repeat(most - frame) };
    let mut wire = Vec::new();
    send(&mut wire, &exact)?;
    assert_eq!(wire.len(), most + 16);
    Ok(())
}

struct FailsOnce<'a> {
    failed: bool,
    rest: &'a [u8],
}

impl io::Read for FailsOnce<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.failed {
            self.failed = true;
            return Err(io::Error::new(ErrorKind::ConnectionReset, "reset"));
        }
        io::Read::read(&mut self.rest, buf)
    }
}

#[test]
fn a_read_that_fails_for_a_reason_other_than_an_interruption_is_not_retried() -> Tested {
    let wire = sent(&sample())?;
    let mut from = FailsOnce { failed: false, rest: &wire };
    let error = receive::<Message>(&mut from).err().ok_or("the failure was swallowed")?;
    assert_eq!(error.kind(), ErrorKind::ConnectionReset);
    Ok(())
}

#[test]
fn a_frame_longer_than_the_callers_own_limit_is_refused_before_its_body_is_read() -> Tested {
    let wire = sent(&sample())?;
    let body = u64::try_from(wire.len())? - 16;
    assert_eq!(receive_within(&mut wire.as_slice(), body)?, Some(sample()));
    let mut from = wire.as_slice();
    let refused = receive_within::<Message>(&mut from, body - 1).err().ok_or("the frame was accepted")?;
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(from.len(), wire.len() - 16);
    let announced = [5000_u64.to_le_bytes(), [0; 8]].concat();
    let small = receive_within::<Message>(&mut announced.as_slice(), 4 << 10).err().ok_or("the frame was accepted")?;
    assert_eq!(small.to_string(), "a message larger than 4 KiB was announced");
    Ok(())
}

#[test]
fn an_order_to_a_worker_crosses_a_stream_as_it_was_sent() -> Tested {
    let orders = [WorkerOrder::Hello { version: 12 }, WorkerOrder::Turn { model: 3 }, WorkerOrder::Bye];
    let mut wire = Vec::new();
    for order in &orders {
        send(&mut wire, order)?;
    }
    let mut from = wire.as_slice();
    for order in &orders {
        assert_eq!(receive::<WorkerOrder>(&mut from)?.as_ref(), Some(order));
    }
    assert_eq!(receive::<WorkerOrder>(&mut from)?, None);
    Ok(())
}
