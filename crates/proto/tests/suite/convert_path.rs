use sift_core::wire::{Damaged, Writer};
use sift_proto::message::{MOST_SKIPPED, Message, Sent, SkippedFile, Ticket};
use sift_proto::readout::MOST_READ_NAME;
use sift_testkit::seeded::Seeded;

fn sent(seeded: &mut Seeded) -> Sent {
    if seeded.below(2) == 0 {
        Sent::Bytes(seeded.bytes(8))
    } else {
        let count = seeded.below(5);
        Sent::Path { path: format!("{} \u{fc}ber \u{4e2d}\u{6587}", seeded.words(count)), size: seeded.draw() }
    }
}

fn skipped(seeded: &mut Seeded) -> SkippedFile {
    let mut words = |most: u64| {
        let count = seeded.below(most);
        seeded.words(count)
    };
    SkippedFile { path: words(4), reason: words(6) }
}

fn leaving_out(files: u64, path: &str, reason: &str) -> Vec<u8> {
    let file = || SkippedFile { path: path.to_owned(), reason: reason.to_owned() };
    let message = Message::Convert {
        call: Ticket { id: 5, urgent: false, budget_ms: 9 },
        name: "pack.zip".to_owned(),
        sent: Sent::Bytes(Vec::new()),
        skipped: (0..files).map(|_| file()).collect(),
    };
    message.encode()
}

fn convert_by(tag: u8) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.byte(9);
    writer.number(5);
    writer.byte(0);
    writer.number(9);
    writer.text("deck.pptx");
    writer.byte(tag);
    writer.text("files/deck.pptx");
    writer.number(70 << 20);
    writer.number(0);
    writer.finish()
}

#[test]
fn random_convert_requests_by_bytes_or_path_survive_encoding_and_decoding() {
    let mut seeded = Seeded::new(41);
    let mut paths = 0_u32;
    for _ in 0..200 {
        let sent = sent(&mut seeded);
        paths += u32::from(matches!(sent, Sent::Path { .. }));
        let call = Ticket { id: seeded.draw(), urgent: seeded.below(2) == 1, budget_ms: 7 };
        let skipped = (0..seeded.below(9)).map(|_| skipped(&mut seeded)).collect();
        let message = Message::Convert { call, name: "note.log".to_owned(), sent, skipped };
        assert_eq!(Message::decode(&message.encode()), Ok(message));
    }
    assert!((50..=150).contains(&paths), "{paths} of 200 went by path");
}

#[test]
fn a_convert_request_by_path_is_read_and_an_unknown_way_of_sending_is_damaged() {
    let expected = Message::Convert {
        call: Ticket { id: 5, urgent: false, budget_ms: 9 },
        name: "deck.pptx".to_owned(),
        sent: Sent::Path { path: "files/deck.pptx".to_owned(), size: 70 << 20 },
        skipped: Vec::new(),
    };
    assert_eq!(Message::decode(&convert_by(1)), Ok(expected));
    for tag in [2_u8, 3, 255] {
        assert_eq!(Message::decode(&convert_by(tag)), Err(Damaged), "a sent tag of {tag}");
    }
}

#[test]
fn a_request_leaves_out_so_many_files_with_names_and_reasons_so_long_and_no_more()
-> Result<(), std::num::TryFromIntError> {
    let longest = "a".repeat(usize::try_from(MOST_READ_NAME)?);
    let longer = "a".repeat(usize::try_from(MOST_READ_NAME.saturating_add(1))?);
    assert_eq!(MOST_SKIPPED, 8);
    let read = |bytes: &[u8]| Message::decode(bytes).map(|message| message.encode() == bytes);
    assert_eq!(read(&leaving_out(8, &longest, &longest)), Ok(true));
    assert_eq!(read(&leaving_out(9, "a", "b")), Err(Damaged));
    assert_eq!(read(&leaving_out(1, &longer, "b")), Err(Damaged));
    assert_eq!(read(&leaving_out(1, "a", &longer)), Err(Damaged));
    Ok(())
}

#[test]
fn the_file_a_worker_reads_has_a_path_so_long_and_no_longer() -> Result<(), std::num::TryFromIntError> {
    let longest = usize::try_from(MOST_READ_NAME)?;
    let reading = |length: usize| Message::Reading { id: 7, path: "a".repeat(length) };
    assert_eq!(Message::decode(&reading(longest).encode()), Ok(reading(longest)));
    assert_eq!(Message::decode(&reading(longest.saturating_add(1)).encode()), Err(Damaged));
    Ok(())
}
