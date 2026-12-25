use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, noted_page, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, BODY_RICH, Msg, SUBJECT, number, stored};
use crate::office::Tested;

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;
const RICH: &[u8] = b"{\\rtf1 Tide}";
const RICH_IN_KOREAN: &[u8] = b"{\\rtf1\\ansi\\ansicpg1361 \\'d0\\'65}";
const PICTURE_ONLY: &[u8] = b"<p><img src=\"pier.png\"></p>";
const ASCII_BELOW_PAGES: [u32; 9] = [50220, 50221, 50222, 50225, 10006, 10007, 10029, 720, 28600];
const SHIFTING_PAGES: [u32; 2] = [50225, 50227];
const LARGER_THAN_A_BLOCK: usize = (1 << 20) + 1;

fn answer(msg: Msg) -> Tested<Result<Vec<Readout>, String>> {
    Ok(read_outlook(msg.build()?).map_err(|refusal| refusal.to_string()))
}

fn body_only(text: &str) -> Vec<Readout> {
    vec![letter("", Vec::new(), vec![paragraph(text)])]
}

fn subject_only(subject: &str) -> Vec<Readout> {
    vec![letter("", vec![field("subject", subject)], vec![piece(Kind::Heading(1), subject)])]
}

fn web_paged(page: u32, body: &[u8]) -> Msg {
    bare(&[number(WEB_PAGE, u64::from(page))]).binary("", BODY_HTML, body)
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn a_narrow_subject_of_single_bytes_under_the_utf16_page_is_not_paired_into_garbage() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_PAGE, 1200)]).narrow("", SUBJECT, b"Harbor plan");
    assert_eq!(answer(msg)?, Ok(subject_only("Harbor plan")));
    Ok(())
}

#[test]
fn a_web_body_of_single_bytes_under_its_own_utf16_page_is_not_paired_into_garbage() -> Tested<()> {
    assert_eq!(answer(web_paged(1200, b"<p>High tide</p>"))?, Ok(body_only("High tide")));
    Ok(())
}

#[test]
fn a_utf16_web_body_without_a_mark_under_the_utf16_message_page_is_read_in_pairs() -> Tested<()> {
    let msg = bare(&[number(MESSAGE_PAGE, 1200)]).binary("", BODY_HTML, &utf16("<p>High tide</p>"));
    assert_eq!(answer(msg)?, Ok(body_only("High tide")));
    Ok(())
}

#[test]
fn a_web_body_in_pairs_is_read_by_its_own_page_and_not_by_the_one_of_the_message() -> Tested<()> {
    let pairs = "<p>High tide</p>".encode_utf16();
    let turned: Vec<u8> = pairs.flat_map(u16::to_be_bytes).collect();
    let pages = [number(MESSAGE_PAGE, 1252), number(WEB_PAGE, 1201)];
    assert_eq!(answer(bare(&pages).binary("", BODY_HTML, &turned))?, Ok(body_only("High tide")));
    let usual = bare(&[number(MESSAGE_PAGE, 1252)]).binary("", BODY_HTML, &utf16("<p>High tide</p>"));
    assert_eq!(answer(usual)?, Ok(body_only("High tide")));
    Ok(())
}

#[test]
fn an_english_web_body_in_a_page_that_holds_ascii_is_read() -> Tested<()> {
    let mut unread = Vec::new();
    for page in ASCII_BELOW_PAGES {
        if answer(web_paged(page, b"<p>All English.</p>"))? != Ok(body_only("All English.")) {
            unread.push(page);
        }
    }
    assert_eq!(unread, Vec::<u32>::new());
    Ok(())
}

#[test]
fn letters_shifted_in_by_an_escape_are_noted_with_the_page_named() -> Tested<()> {
    let mut answers = Vec::new();
    for page in SHIFTING_PAGES {
        answers.push(answer(web_paged(page, b"<p>\x1B$)C\x0EGQ\x0F</p>"))?);
    }
    let expected = SHIFTING_PAGES.map(|page| Ok(vec![letter("", Vec::new(), vec![noted_page("text", page)])]));
    assert_eq!(answers, expected);
    Ok(())
}

#[test]
fn a_zero_at_the_end_of_a_web_body_is_no_text() -> Tested<()> {
    let unnamed = bare(&[]).binary("", BODY_HTML, b"<p>High tide</p>\0");
    let named = bare(&[number(MESSAGE_PAGE, 1252)]).binary("", BODY_HTML, b"<p>High tide</p>\0");
    assert_eq!([answer(unnamed)?, answer(named)?], [Ok(body_only("High tide")), Ok(body_only("High tide"))]);
    Ok(())
}

#[test]
fn a_web_body_of_a_single_zero_leaves_the_rich_body_to_be_read() -> Tested<()> {
    let msg = bare(&[]).binary("", BODY_HTML, b"\0").binary("", BODY_RICH, &stored(RICH)?);
    assert_eq!(answer(msg)?, Ok(body_only("Tide")));
    Ok(())
}

#[test]
fn a_web_body_that_cannot_be_read_leaves_the_rich_body_to_be_read() -> Tested<()> {
    let msg = web_paged(1361, b"<p>\xD0\x65</p>").binary("", BODY_RICH, &stored(RICH)?);
    assert_eq!(answer(msg)?, Ok(body_only("Tide")));
    Ok(())
}

#[test]
fn a_damaged_rich_body_beside_a_web_body_without_words_is_not_passed_over_in_silence() -> Tested<()> {
    let web = || bare(&[]).wide("", SUBJECT, "Harbor plan").binary("", BODY_HTML, PICTURE_ONLY);
    let damaged = answer(web().binary("", BODY_RICH, b"short"))?;
    assert_ne!(damaged, answer(web())?);
    Ok(())
}

#[test]
fn a_web_body_whose_table_is_too_large_for_a_block_is_refused_alone_and_passed_over_beside_a_rich_one() -> Tested<()> {
    let web = format!("<table><tr><td>a<td>b<tr><td>c<td>{}</table>", "a".repeat(LARGER_THAN_A_BLOCK));
    let alone = bare(&[]).binary("", BODY_HTML, web.as_bytes());
    let beside = bare(&[]).binary("", BODY_HTML, web.as_bytes()).binary("", BODY_RICH, &stored(RICH)?);
    let refused = "the converter produced blocks beyond the size limit: split the file";
    assert_eq!(answer(alone)?, Err(refused.to_owned()));
    assert_eq!(answer(beside)?, Ok(body_only("Tide")));
    Ok(())
}

#[test]
fn of_two_bodies_that_cannot_be_read_the_first_says_why() -> Tested<()> {
    let unread = web_paged(50225, b"<p>\x1B$)C\x0EGQ\x0F</p>").binary("", BODY_RICH, &stored(RICH_IN_KOREAN)?);
    assert_eq!(answer(unread)?, Ok(vec![letter("", Vec::new(), vec![noted_page("text", 50225)])]));
    let rich = bare(&[]).binary("", BODY_RICH, &stored(RICH_IN_KOREAN)?);
    assert_eq!(answer(rich)?, Ok(vec![letter("", Vec::new(), vec![noted_page("text", 1361)])]));
    let web = format!("<table><tr><td>a<td>b<tr><td>c<td>{}</table>", "a".repeat(LARGER_THAN_A_BLOCK));
    let broken = bare(&[]).binary("", BODY_HTML, web.as_bytes()).binary("", BODY_RICH, b"short");
    let refused = "the converter produced blocks beyond the size limit: split the file";
    assert_eq!(answer(broken)?, Err(refused.to_owned()));
    Ok(())
}
