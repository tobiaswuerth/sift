use std::fs;

use sift_convert::PdfLibrary;
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::readout::{Body, Readout};

use crate::mail_build::{attached, headed, mixed};
use crate::msg_build::{TOP_HEADER, standard_msg, texts};
use crate::office::Tested;
use crate::pdf_kit::{Pdf, Sheet, asked, drawn_of, read_pdf, read_via, told_back, unanswered, wanted};
use crate::tarred_kit::{BLOCK, gzip, plain};
use crate::zipped::{archive, listing, raw, unread};

const NOT_HELD: &str = "does not hold the file whose pages were asked for: sync again";
const NO_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";
const NO_PAGES: &str = "has no pages that can be drawn";

fn sized(width: u32) -> Vec<u8> {
    let boxes = format!("/MediaBox [0 0 {width} 100]");
    Sheet { boxes: &boxes, resources: "", content: "", more: Vec::new() }.bytes()
}

fn width_drawn(name: &str, bytes: Vec<u8>, within: &str) -> Tested<u32> {
    match drawn_of(name, Sent::Bytes(bytes), wanted(within, &[1], 100))?.as_slice() {
        [Message::Drawn { page, .. }] => Ok(page.width),
        other => Err(format!("one drawn page: {other:?}").into()),
    }
}

fn assert_unanswered(name: &str, bytes: Vec<u8>, within: &str, reason: &str) -> Tested<()> {
    let answers = drawn_of(name, Sent::Bytes(bytes), wanted(within, &[1], 100))?;
    assert_eq!(answers, unanswered(reason), "{name} {within}");
    Ok(())
}

const fn reason(readout: &Readout) -> Option<&str> {
    if let Body::Refused(reason) = &readout.body { Some(reason.as_str()) } else { None }
}

#[test]
fn a_page_of_a_file_inside_another_is_drawn_from_every_kind_of_holder() -> Tested<()> {
    let entries: &[(&str, &[u8])] = &[("other.pdf", &sized(20)), ("scans/quay.pdf", &sized(50))];
    let mail = mixed("cut", &headed(&[]), "See the scan", &[attached("quay.pdf", "application/pdf", &sized(50))]);
    let outlook = standard_msg("", TOP_HEADER).attachment("", 0, &texts("quay.pdf", &sized(50))).build()?;
    assert_eq!(width_drawn("pack.zip", archive(entries)?, "scans/quay.pdf")?, 50);
    assert_eq!(width_drawn("pack.tar", plain(entries), "scans/quay.pdf")?, 50);
    assert_eq!(width_drawn("pack.tar.gz", gzip(&plain(entries)), "scans/quay.pdf")?, 50);
    assert_eq!(width_drawn("quay.pdf.gz", gzip(&sized(50)), "quay.pdf")?, 50);
    assert_eq!(width_drawn("note.eml", mail, "quay.pdf")?, 50);
    assert_eq!(width_drawn("note.msg", outlook, "quay.pdf")?, 50);
    Ok(())
}

#[test]
fn a_file_three_holders_deep_is_drawn_and_one_four_deep_is_refused() -> Tested<()> {
    let one = archive(&[("quay.pdf", &sized(50))])?;
    let two = plain(&[("quay.pdf", &sized(20)), ("one.zip", &one)]);
    let three = archive(&[("quay.pdf", &sized(30)), ("two.tar", &two)])?;
    assert_eq!(width_drawn("three.zip", three.clone(), "two.tar/one.zip/quay.pdf")?, 50);
    assert_eq!(width_drawn("three.zip", three.clone(), "two.tar/quay.pdf")?, 20);
    assert_eq!(width_drawn("three.zip", three.clone(), "quay.pdf")?, 30);
    let four = archive(&[("three.zip", &three)])?;
    let too_deep = "lies inside more than three archives: unpack it";
    assert_unanswered("four.zip", four, "three.zip/two.tar/one.zip/quay.pdf", too_deep)
}

#[test]
fn of_two_files_of_one_name_the_first_is_drawn_as_it_is_the_one_that_is_read() -> Tested<()> {
    let twice = plain(&[("quay.pdf", &sized(50)), ("quay.pdf", &sized(20))]);
    assert_eq!(width_drawn("pack.tar", twice, "quay.pdf")?, 50);
    Ok(())
}

#[test]
fn an_archive_is_read_no_further_than_the_file_asked_for() -> Tested<()> {
    let entries: &[(&str, &[u8])] = &[("quay.pdf", &sized(50)), ("plan.txt", b"Harbour plan")];
    let mut torn = plain(entries);
    torn.truncate(plain(&[("quay.pdf", &sized(50))]).len().saturating_sub(BLOCK));
    assert_eq!(width_drawn("pack.tar", torn.clone(), "quay.pdf")?, 50);
    let answers = drawn_of("pack.tar", Sent::Bytes(torn), wanted("plan.txt.pdf", &[1], 100))?;
    assert!(matches!(answers.as_slice(), [Message::Refused { .. }]), "{answers:?}");
    Ok(())
}

#[test]
fn a_file_that_only_begins_with_the_name_asked_for_is_passed_over() -> Tested<()> {
    let entries: &[(&str, &[u8])] =
        &[("scan.log", b"Scanned"), ("scan.log/quay.pdf.log", b"Quay"), ("scan.log/quay.pdf", &sized(50))];
    assert_eq!(width_drawn("pack.zip", archive(entries)?, "scan.log/quay.pdf")?, 50);
    assert_unanswered("pack.zip", archive(entries)?, "can.log/quay.pdf", NOT_HELD)?;
    assert_unanswered("pack.zip", archive(entries)?, "scan.log/quay.pd.pdf", NOT_HELD)
}

#[test]
fn a_file_that_cannot_be_taken_out_is_refused_as_it_is_when_the_holder_is_read() -> Tested<()> {
    let mut sealed = archive(&[("quay.pdf", &sized(50))])?;
    for (mark, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let place = sealed.windows(4).position(|bytes| bytes == mark).ok_or("a header")?.saturating_add(flags);
        *sealed.get_mut(place).ok_or("the flags")? |= 1;
    }
    let pack = archive(&[("sealed.zip", &sealed), ("broken.zip", b"no archive"), ("quay.pdf", &sized(20))])?;
    let read = read_pdf("pack.zip", Sent::Bytes(pack.clone()))?;
    for (refused, within) in
        [("sealed.zip/quay.pdf", "sealed.zip/quay.pdf"), ("broken.zip", "broken.zip/scans/quay.pdf")]
    {
        let reasons: Vec<&str> = read.iter().filter(|one| one.name == refused).filter_map(reason).collect();
        let [told] = reasons.as_slice() else { return Err(format!("one refusal of {refused}: {reasons:?}").into()) };
        assert_unanswered("pack.zip", pack.clone(), within, told)?;
    }
    Ok(())
}

#[test]
fn a_file_without_pages_is_refused_by_that() -> Tested<()> {
    let pack = archive(&[("plan.txt", b"Harbour plan"), ("quay.pdf", &sized(50))])?;
    assert_unanswered("note.log", b"Harbour plan".to_vec(), "", NO_PAGES)?;
    assert_unanswered("note.txt", b"Harbour plan".to_vec(), "", NO_PAGES)?;
    assert_unanswered("pack.zip", pack.clone(), "", NO_PAGES)?;
    assert_unanswered("pack.zip", pack.clone(), "plan.txt", NO_PAGES)?;
    assert_unanswered("pack.zip", pack, "gone.pdf", NOT_HELD)?;
    assert_unanswered("quay.pdf", sized(50), "inner.pdf", NOT_HELD)?;
    assert_unanswered(
        "pack.zip",
        b"no archive".to_vec(),
        "quay.pdf",
        "the file is not a readable archive: invalid Zip archive: Could not find EOCD",
    )
}

#[test]
fn a_file_named_by_its_path_is_drawn_and_one_that_changed_or_is_gone_fails_without_being_refused() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let bytes = Pdf::new().blank(2).bytes();
    let path = folder.path().join("quay.pdf");
    fs::write(&path, &bytes)?;
    let size = u64::try_from(bytes.len())?;
    let sent = |told: u64| Sent::Path { path: path.to_string_lossy().into_owned(), size: told };
    let by_path = drawn_of("quay.pdf", sent(size), wanted("", &[1, 2], 40))?;
    assert_eq!(by_path, drawn_of("quay.pdf", Sent::Bytes(bytes), wanted("", &[1, 2], 40))?);
    assert_eq!(by_path.len(), 2);
    let changed = drawn_of("quay.pdf", sent(size.saturating_add(1)), wanted("", &[1, 2], 40))?;
    assert_eq!(changed, [Message::Failed { id: 7, reason: "changed while it was read: sync again".to_owned() }]);
    fs::remove_file(&path)?;
    let gone = drawn_of("quay.pdf", sent(size), wanted("", &[1, 2], 40))?;
    let [Message::Failed { id: 7, reason }] = gone.as_slice() else { return Err(format!("{gone:?}").into()) };
    assert!(reason.starts_with("cannot be read: "), "{reason}");
    Ok(())
}

#[test]
fn without_the_pdf_library_a_file_fails_without_being_refused() -> Tested<()> {
    let sent = Sent::Bytes(Pdf::new().blank(1).bytes());
    let read = asked(1, "quay.pdf", sent.clone());
    let call = Ticket { id: 2, urgent: false, budget_ms: 0 };
    let draw = Message::Draw { call, name: "quay.pdf".to_owned(), sent, wanted: wanted("", &[1], 40) };
    let expected = [1, 2].map(|id| Message::Failed { id, reason: NO_LIBRARY.to_owned() });
    assert_eq!(told_back(&mut PdfLibrary::at(None), &[read, draw])?, expected);
    Ok(())
}

#[test]
fn without_the_pdf_library_a_file_inside_another_is_told_as_unread_and_the_rest_is_read() -> Tested<()> {
    let inside = archive(&[("quay.pdf", &sized(50))])?;
    let pack = archive(&[("quay.pdf", &sized(50)), ("inside.zip", &inside), ("kept.txt", b"Kept\n")])?;
    let expected = vec![
        listing("", &["inside.zip", "kept.txt", "quay.pdf"]),
        listing("inside.zip", &["quay.pdf"]),
        unread("inside.zip/quay.pdf", NO_LIBRARY),
        raw("kept.txt", b"Kept\n"),
        unread("quay.pdf", NO_LIBRARY),
    ];
    assert_eq!(read_via(&mut PdfLibrary::at(None), "pack.zip", Sent::Bytes(pack))?, expected);
    Ok(())
}
