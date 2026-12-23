use sift_core::text::Kind;

use crate::html_text::prose;
use crate::mail_build::{eml, field, letter, paragraph, piece, read_mail, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, BODY_RICH, BODY_TEXT, Msg, SUBJECT, number, stored};
use crate::office::{Tested, convert, joined};
use crate::zipped::raw;

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;

struct Script {
    label: &'static str,
    page: u32,
    bytes: &'static [u8],
    text: &'static str,
}

const SCRIPTS: &[Script] = &[
    Script { label: "shift_jis", page: 932, bytes: b"\x93\xFA\x96\x7B\x8C\xEA", text: "日本語" },
    Script { label: "euc-jp", page: 51932, bytes: b"\xC6\xFC\xCB\xDC\xB8\xEC", text: "日本語" },
    Script { label: "iso-2022-jp", page: 50220, bytes: b"\x1B$BF|K\\8l\x1B(B", text: "日本語" },
    Script { label: "gb2312", page: 936, bytes: b"\xD6\xD0\xCE\xC4", text: "中文" },
    Script { label: "gb18030", page: 54936, bytes: b"\xD6\xD0\x81\x30\x81\x30", text: "中\u{80}" },
    Script { label: "big5", page: 950, bytes: b"\xA4\xA4\xA4\xE5", text: "中文" },
    Script { label: "euc-kr", page: 949, bytes: b"\xC7\xD1\xB1\xDB", text: "한글" },
    Script { label: "iso-8859-3", page: 28593, bytes: b"\xB1\xF5", text: "ħġ" },
    Script { label: "iso-8859-6", page: 28596, bytes: b"\xE3\xE4", text: "كل" },
    Script { label: "iso-8859-8", page: 28598, bytes: b"\xE9\xED", text: "ים" },
    Script { label: "iso-8859-10", page: 28600, bytes: b"\xBD\xE7", text: "―į" },
    Script { label: "iso-8859-14", page: 28604, bytes: b"\xD0\xF7", text: "Ŵṫ" },
    Script { label: "iso-8859-16", page: 28606, bytes: b"\xBA\xFE", text: "șț" },
    Script { label: "x-mac-cyrillic", page: 10007, bytes: b"\x8F\xF0\xE8", text: "При" },
];

fn quoted(bytes: &[u8]) -> String {
    joined(bytes, |byte| format!("={byte:02X}"))
}

fn subjected(page: u32, bytes: &[u8]) -> Msg {
    bare(&[number(MESSAGE_PAGE, u64::from(page))]).narrow("", SUBJECT, bytes)
}

#[test]
fn a_mail_in_each_set_shows_its_subject_its_text_and_the_name_of_its_file() -> Tested<()> {
    for Script { label, bytes, text, .. } in SCRIPTS {
        let subject = format!("=?{label}?Q?{}?=", quoted(bytes));
        let kind = format!("text/plain; charset={label}");
        let head = eml(&[("Subject", &subject), ("Content-Type", &kind), ("Content-Transfer-Encoding", "8bit")], "");
        let read = read_mail([head, bytes.to_vec()].concat())?;
        let pieces = vec![piece(Kind::Heading(1), text), paragraph(text)];
        assert_eq!(read, [letter("", vec![field("subject", text)], pieces)], "{label}");
    }
    Ok(())
}

#[test]
fn a_file_name_in_a_chinese_set_names_the_file() -> Tested<()> {
    let part = "Content-Disposition: attachment; filename*=gb2312''%D6%D0%CE%C4.txt\r\n\r\nTide\r\n";
    let head = eml(&[("Content-Type", "multipart/mixed; boundary=outer")], "");
    let read = read_mail([head, format!("--outer\r\n{part}--outer--\r\n").into_bytes()].concat())?;
    assert_eq!(read.get(1), Some(&raw("中文.txt", b"Tide")));
    Ok(())
}

#[test]
fn an_outlook_message_in_each_page_shows_its_subject_and_its_text() -> Tested<()> {
    for Script { page, bytes, text, .. } in SCRIPTS {
        let read = read_outlook(subjected(*page, bytes).narrow("", BODY_TEXT, bytes).build()?)?;
        let pieces = vec![piece(Kind::Heading(1), text), paragraph(text)];
        assert_eq!(read, [letter("", vec![field("subject", text)], pieces)], "{page}");
    }
    Ok(())
}

#[test]
fn an_outlook_web_body_in_each_page_is_read() -> Tested<()> {
    for Script { page, bytes, text, .. } in SCRIPTS {
        let body = [b"<p>", *bytes, b"</p>"].concat();
        let msg = bare(&[number(WEB_PAGE, u64::from(*page))]).binary("", BODY_HTML, &body);
        assert_eq!(read_outlook(msg.build()?)?, [letter("", Vec::new(), vec![paragraph(text)])], "{page}");
    }
    Ok(())
}

#[test]
fn a_rich_text_in_each_page_is_read_by_itself_and_as_the_body_of_a_message() -> Tested<()> {
    for Script { page, bytes, text, .. } in SCRIPTS {
        let letters = joined(*bytes, |byte| format!("\\'{byte:02x}"));
        let rich = format!("{{\\rtf1\\ansicpg{page} {letters}}}").into_bytes();
        let body = stored(&rich)?;
        assert_eq!(convert("note.rtf", rich)?, [prose(text)], "{page}");
        let read = read_outlook(bare(&[]).binary("", BODY_RICH, &body).build()?)?;
        assert_eq!(read, [letter("", Vec::new(), vec![paragraph(text)])], "{page}");
    }
    Ok(())
}

#[test]
fn a_letter_whose_second_byte_is_written_as_a_plain_sign_is_read() -> Tested<()> {
    let rich = b"{\\rtf1{\\fonttbl{\\f0\\fcharset128 Mincho;}{\\f1\\fcharset134 Song;}}\\f0\\'83e\\'83X\\f1\\'d6\\'d0}";
    assert_eq!(convert("note.rtf", rich.to_vec())?, [prose("テス中")]);
    Ok(())
}

#[test]
fn half_a_letter_at_the_end_becomes_the_replacement_mark_and_loses_nothing_before_it() -> Tested<()> {
    let read = read_outlook(subjected(932, b"\x93\xFA\x96").build()?)?;
    assert_eq!(read, [letter("", vec![field("subject", "日\u{fffd}")], vec![piece(Kind::Heading(1), "日\u{fffd}")])]);
    Ok(())
}
