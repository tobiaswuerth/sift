use std::fs;
use std::io;

use sift_convert::{ConverterKind, PdfLibrary};
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;

use crate::office::{Tested, read_sent};
use crate::pdf_kit::{
    Pdf, asked, fields, installed, library_name, library_path, paragraph_blocks, read_pdf, read_via, readout,
    real_library, refusal_via, served, stream, with_content,
};
use crate::zipped::{archive, listing, raw, refused, sourced};

const FIELD_ROOM: usize = 1 << 10;
const NO_LIBRARY: &str = "cannot be read without sift's PDF library: put it beside sift-convert";
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const SHIFTS: [u32; 4] = [18, 12, 6, 0];

fn base64(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let mut padded = [0_u8; 3];
        for (slot, byte) in padded.iter_mut().zip(chunk) {
            *slot = *byte;
        }
        let [first, second, third] = padded;
        let group = (u32::from(first) << 16) | (u32::from(second) << 8) | u32::from(third);
        for (place, shift) in SHIFTS.iter().enumerate() {
            let index = usize::try_from((group >> shift) & 63).unwrap_or(0);
            text.push(if place <= chunk.len() { char::from(BASE64.get(index).copied().unwrap_or(b'=')) } else { '=' });
        }
    }
    text.as_bytes().chunks(76).map(|line| String::from_utf8_lossy(line).into_owned()).collect::<Vec<_>>().join("\r\n")
}

fn harbor() -> Pdf {
    Pdf::new()
        .page(&["Harbor lights", "Northvale pier"])
        .page(&["Second page of Northvale"])
        .page(&["Third", "page", "ends here"])
        .described("Harbor Plan", "Ada Example")
}

fn harbor_readout(name: &str) -> Readout {
    let blocks =
        paragraph_blocks(&["Harbor lights\nNorthvale pier", "Second page of Northvale", "Third\npage\nends here"]);
    readout(name, fields(Some("Harbor Plan"), Some("Ada Example"), 3, 0), blocks)
}

fn mail(attachment: &[u8]) -> Vec<u8> {
    let head = "From: Ada Example <ada@example.com>\r\nTo: Ben Example <ben@example.com>\r\nSubject: Plan\r\n\
                MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n";
    let text = "--b1\r\nContent-Type: text/plain\r\n\r\nSee the plan.\r\n";
    let part = "--b1\r\nContent-Type: application/pdf; name=\"plan.pdf\"\r\n\
                Content-Disposition: attachment; filename=\"plan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\n";
    format!("{head}{text}{part}{}\r\n--b1--\r\n", base64(attachment)).into_bytes()
}

#[test]
fn a_pdf_in_any_case_is_the_kind_pdf_that_does_not_nest() {
    let expected = Some(ConverterKind { name: "pdf".to_owned(), version: 13, nests: false });
    for name in ["plan.pdf", "plan.PDF", "plan.Pdf"] {
        assert_eq!(sift_convert::kind(name), expected, "{name}");
    }
}

#[test]
fn a_file_of_three_pages_gives_a_block_for_each_page_and_its_fields() -> Tested<()> {
    let readouts = read_pdf("plan.pdf", Sent::Bytes(harbor().bytes()))?;
    assert_eq!(readouts, vec![harbor_readout("")]);
    Ok(())
}

#[test]
fn a_page_without_text_gives_no_block_and_is_counted() -> Tested<()> {
    let bytes = Pdf::new().page(&["First words"]).page(&[]).page(&["Third words"]).bytes();
    let blocks = paragraph_blocks(&["First words", "", "Third words"]);
    let expected = vec![readout("", fields(None, None, 3, 1), blocks)];
    assert_eq!(read_pdf("plan.pdf", Sent::Bytes(bytes))?, expected);
    Ok(())
}

#[test]
fn a_file_whose_pages_all_lack_text_gives_no_block() -> Tested<()> {
    let bytes = Pdf::new().blank(2).bytes();
    let expected = vec![readout("", fields(None, None, 2, 2), Vec::new())];
    assert_eq!(read_pdf("plan.pdf", Sent::Bytes(bytes))?, expected);
    Ok(())
}

#[test]
fn an_empty_or_blank_title_or_author_is_left_out_and_the_rest_is_trimmed() -> Tested<()> {
    let page = ["Some words"];
    let blocks = || paragraph_blocks(&page);
    let mut library = real_library();
    let blank_author = Pdf::new().page(&page).described("  Harbor Plan ", "   ").bytes();
    let expected = vec![readout("", fields(Some("Harbor Plan"), None, 1, 0), blocks())];
    assert_eq!(read_via(&mut library, "plan.pdf", Sent::Bytes(blank_author))?, expected);
    let no_title = Pdf::new().page(&page).described("", "Ada Example").bytes();
    let expected_author = vec![readout("", fields(None, Some("Ada Example"), 1, 0), blocks())];
    assert_eq!(read_via(&mut library, "plan.pdf", Sent::Bytes(no_title))?, expected_author);
    Ok(())
}

#[test]
fn a_title_or_author_too_long_for_a_field_is_told_before_the_pages() -> Tested<()> {
    let (fits, long) = ("a".repeat(FIELD_ROOM), "b".repeat(FIELD_ROOM + 1));
    let page = ["Some words"];
    let read = read_pdf("plan.pdf", Sent::Bytes(Pdf::new().page(&page).described(&fits, &long).bytes()))?;
    let told = Piece { kind: Kind::Paragraph, text: format!("Author: {long}"), place: None, marked: false };
    let blocks = [vec![told], paragraph_blocks(&page)].concat();
    assert_eq!(read, vec![readout("", fields(Some(&fits), None, 1, 0), blocks)]);
    Ok(())
}

#[test]
fn a_title_holds_no_control_characters() -> Tested<()> {
    let page = ["Some words"];
    let bytes = Pdf::new().page(&page).described("Har\\007bor\\tPlan\\007", "\\007").bytes();
    let expected = vec![readout("", fields(Some("Harbor Plan"), None, 1, 0), paragraph_blocks(&page))];
    assert_eq!(read_pdf("plan.pdf", Sent::Bytes(bytes))?, expected);
    Ok(())
}

#[test]
fn two_pdfs_through_one_call_are_both_read_by_the_library_once_opened() -> Tested<()> {
    let first = Pdf::new().page(&["First file"]).bytes();
    let second = Pdf::new().page(&["Second file"]).page(&["More"]).bytes();
    let calls = [asked(1, "a.pdf", Sent::Bytes(first)), asked(2, "b.pdf", Sent::Bytes(second))];
    let mut library = real_library();
    let answers = served(&mut library, &calls)?;
    let expected = vec![
        Ok(vec![readout("", fields(None, None, 1, 0), paragraph_blocks(&["First file"]))]),
        Ok(vec![readout("", fields(None, None, 2, 0), paragraph_blocks(&["Second file", "More"]))]),
    ];
    assert_eq!(answers, expected);
    Ok(())
}

#[test]
fn text_outside_ascii_comes_out_as_the_right_letters() -> Tested<()> {
    let bytes = Pdf::new().page(&["M\\374nchen \\344\\366\\337 Z\\374rich"]).bytes();
    let expected =
        vec![readout("", fields(None, None, 1, 0), paragraph_blocks(&["M\u{fc}nchen \u{e4}\u{f6}\u{df} Z\u{fc}rich"]))];
    assert_eq!(read_pdf("plan.pdf", Sent::Bytes(bytes))?, expected);
    Ok(())
}

#[test]
fn without_a_library_a_pdf_is_refused_with_the_advice_to_put_it_beside_the_program() -> Tested<()> {
    let bytes = harbor().bytes();
    let plain = read_sent("plan.pdf", Sent::Bytes(bytes.clone())).err().ok_or("a refusal")?.to_string();
    assert_eq!(plain, NO_LIBRARY);
    assert_eq!(refusal_via(&mut PdfLibrary::at(None), bytes.clone())?, NO_LIBRARY);
    assert_eq!(
        refusal_via(&mut PdfLibrary::beside(Err(io::Error::other("no program")), None, &library_name()), bytes)?,
        NO_LIBRARY
    );
    Ok(())
}

#[test]
fn a_path_that_names_no_library_is_refused_with_the_loaders_error_in_brackets() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let absent = folder.path().join(library_name());
    let said = refusal_via(&mut PdfLibrary::at(Some(absent)), harbor().bytes())?;
    assert!(said.starts_with(&format!("{NO_LIBRARY} (")) && said.ends_with(')'), "{said}");
    assert!(said.len() > NO_LIBRARY.len().saturating_add(3), "{said}");
    Ok(())
}

#[test]
fn the_library_beside_the_program_is_used() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let program = installed(folder.path())?;
    let beside = read_via(
        &mut PdfLibrary::beside(Ok(program), None, &library_name()),
        "plan.pdf",
        Sent::Bytes(harbor().bytes()),
    )?;
    assert_eq!(beside, vec![harbor_readout("")]);
    Ok(())
}

#[test]
fn a_program_with_no_library_beside_it_is_refused_and_a_wrong_name_beats_the_library_beside_it() -> Tested<()> {
    let with = tempfile::tempdir()?;
    let without = tempfile::tempdir()?;
    let program = installed(with.path())?;
    let empty = without.path().join(program.file_name().ok_or("a name")?);
    let lacking = refusal_via(&mut PdfLibrary::beside(Ok(empty), None, &library_name()), harbor().bytes())?;
    assert!(lacking.starts_with(&format!("{NO_LIBRARY} (")), "{lacking}");
    let wrong = without.path().join("absent").into_os_string();
    let loses = refusal_via(&mut PdfLibrary::beside(Ok(program), Some(wrong), &library_name()), harbor().bytes())?;
    assert!(loses.starts_with(&format!("{NO_LIBRARY} (")), "{loses}");
    Ok(())
}

#[test]
fn a_named_library_is_used_though_the_program_has_none_beside_it() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let empty = folder.path().join("sift-convert");
    let named = library_path()?.into_os_string();
    let wins = read_via(
        &mut PdfLibrary::beside(Ok(empty), Some(named), &library_name()),
        "plan.pdf",
        Sent::Bytes(harbor().bytes()),
    )?;
    assert_eq!(wins, vec![harbor_readout("")]);
    Ok(())
}

#[test]
fn the_same_pdf_by_path_gives_the_readout_it_gives_as_bytes() -> Tested<()> {
    let bytes = harbor().bytes();
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("plan.pdf");
    fs::write(&path, &bytes)?;
    let size = u64::try_from(bytes.len())?;
    let mut library = real_library();
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size };
    let by_path = read_via(&mut library, "plan.pdf", sent)?;
    assert_eq!(by_path, read_via(&mut library, "plan.pdf", Sent::Bytes(bytes))?);
    assert_eq!(by_path, vec![harbor_readout("")]);
    Ok(())
}

#[test]
fn a_pdf_in_a_zip_keeps_its_fields_and_blocks_under_its_path() -> Tested<()> {
    let plan = harbor().bytes();
    let zipped = archive(&[("docs/plan.pdf", &plan)])?;
    let expected = vec![listing("", &["docs/plan.pdf"]), sourced(harbor_readout("docs/plan.pdf"), &plan)];
    assert_eq!(read_pdf("pack.zip", Sent::Bytes(zipped))?, expected);
    Ok(())
}

#[test]
fn a_damaged_pdf_in_a_zip_is_refused_alone_and_the_other_files_are_read() -> Tested<()> {
    let mut library = real_library();
    let damaged = b"%PDF-1.4 damaged".to_vec();
    let reason = refusal_via(&mut library, damaged.clone())?;
    let zipped = archive(&[("bad.pdf", &damaged), ("kept.txt", b"Kept\n")])?;
    let expected = vec![listing("", &["bad.pdf", "kept.txt"]), refused("bad.pdf", &reason), raw("kept.txt", b"Kept\n")];
    assert_eq!(read_via(&mut library, "pack.zip", Sent::Bytes(zipped))?, expected);
    Ok(())
}

#[test]
fn a_pdf_by_path_whose_size_changed_is_refused_before_the_library_is_asked() -> Tested<()> {
    let bytes = harbor().bytes();
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("plan.pdf");
    fs::write(&path, &bytes)?;
    let told = u64::try_from(bytes.len())?.saturating_add(1);
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size: told };
    let refused_by_path = read_via(&mut PdfLibrary::at(None), "plan.pdf", sent).err().ok_or("a refusal")?.to_string();
    assert_eq!(refused_by_path, "changed while it was read: sync again");
    Ok(())
}

#[test]
fn a_pdf_by_path_of_more_than_sixty_four_mebibytes_is_refused_before_the_library_is_asked() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("plan.pdf");
    let size = (64_u64 << 20).saturating_add(1);
    fs::File::create(&path)?.set_len(size)?;
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size };
    let said = read_via(&mut PdfLibrary::at(None), "plan.pdf", sent).err().ok_or("a refusal")?.to_string();
    assert_eq!(said, "is larger than 64 MiB: split the file");
    Ok(())
}

#[test]
fn a_pdf_attached_to_a_mail_keeps_its_fields_and_blocks_under_its_name() -> Tested<()> {
    let plan = harbor().bytes();
    let readouts = read_pdf("letter.eml", Sent::Bytes(mail(&plan)))?;
    let attached: Vec<&Readout> = readouts.iter().filter(|held| held.name == "plan.pdf").collect();
    assert_eq!(attached, vec![&sourced(harbor_readout("plan.pdf"), &plan)]);
    assert_eq!(readouts.len(), 2);
    Ok(())
}

#[test]
fn text_that_lies_outside_its_page_is_read_letter_by_letter() -> Tested<()> {
    let outside = with_content(stream("", b"BT /F1 12 Tf -300 -300 Td (Ledger of the quay) Tj ET"));
    let read = read_pdf("outside.pdf", Sent::Bytes(outside))?;
    assert_eq!(read, vec![readout("", fields(None, None, 1, 0), paragraph_blocks(&["Ledger of the quay"]))]);
    Ok(())
}

#[test]
fn a_word_hyphenated_at_a_lines_end_keeps_its_hyphen_and_its_line_break() -> Tested<()> {
    let bytes = Pdf::new().page(&["The pier is an exam-", "ple of careful work"]).bytes();
    let readouts = read_pdf("pier.pdf", Sent::Bytes(bytes))?;
    let blocks = paragraph_blocks(&["The pier is an exam-\nple of careful work"]);
    assert_eq!(readouts, vec![readout("", fields(None, None, 1, 0), blocks)]);
    Ok(())
}
