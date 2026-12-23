use std::path::Path;

use sift_core::text::Kind;
use sift_testkit::golden::assert_golden;

use crate::html_text::prose;
use crate::mail_build::{eml, field, letter, noted_page, paragraph, piece, read_mail, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, BODY_RICH, BODY_TEXT, Msg, SUBJECT, number, stored};
use crate::office::{Tested, convert, joined};
use crate::zipped::raw;

const MESSAGE_PAGE: u16 = 0x3FFD;
const WEB_PAGE: u16 = 0x3FDE;

const ONE_BYTE_PAGES: [u32; 32] = [
    437, 850, 866, 874, 1250, 1251, 1252, 1253, 1254, 1255, 1256, 1257, 1258, 10000, 10007, 20866, 21866, 28591, 28592,
    28593, 28594, 28595, 28596, 28597, 28598, 28599, 28600, 28603, 28604, 28605, 28606, 38598,
];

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

#[test]
fn western_letters_under_the_utf8_page_are_kept_and_one_bad_byte_among_utf8_letters_is_marked() -> Tested<()> {
    let western = b"Caf\xE9 \xE0 la mer";
    let spoiled = b"Caf\xC3\xA9 \xC3\xA0 la m\xE8re";
    let even = b"\xC3\xA9t\xE9";
    let cases = [(&western[..], "Café à la mer"), (&spoiled[..], "Café à la m\u{fffd}re"), (&even[..], "ét\u{fffd}")];
    for (bytes, text) in cases {
        let expected = [letter("", vec![field("subject", text)], vec![piece(Kind::Heading(1), text)])];
        assert_eq!(read_outlook(subjected(65001, bytes).build()?)?, expected);
        let kind = [("Content-Type", "text/plain; charset=utf-8"), ("Content-Transfer-Encoding", "8bit")];
        let read = read_mail([eml(&kind, ""), bytes.to_vec()].concat())?;
        assert_eq!(read, [letter("", Vec::new(), vec![paragraph(text)])]);
        let letters = joined(bytes, |byte| format!("\\'{byte:02x}"));
        assert_eq!(convert("note.rtf", format!("{{\\rtf1\\ansicpg65001 {letters}}}").into_bytes())?, [prose(text)]);
    }
    Ok(())
}

#[test]
fn half_width_letters_shifted_into_a_japanese_text_are_noted_and_the_rest_is_read() -> Tested<()> {
    for page in [50220, 50221, 50222] {
        let shifted = read_outlook(subjected(page, b"\x0E6E\x0F").build()?)?;
        assert_eq!(shifted, [letter("", Vec::new(), vec![noted_page("subject", page)])]);
        let escaped = read_outlook(subjected(page, b"\x1B(I6E\x1B(B").build()?)?;
        assert_eq!(escaped, [letter("", vec![field("subject", "ｶﾅ")], vec![piece(Kind::Heading(1), "ｶﾅ")])]);
    }
    let kind = [("Content-Type", "text/plain; charset=iso-2022-jp"), ("Content-Transfer-Encoding", "7bit")];
    let read = read_mail([eml(&kind, ""), b"\x0E6E\x0F".to_vec()].concat())?;
    let note = "The text of this message is written in the character set iso-2022-jp, which is not read: open the \
                message in a mail program to read it";
    assert_eq!(read, [letter("", Vec::new(), vec![paragraph(note)])]);
    Ok(())
}

#[test]
fn a_malformed_pair_in_the_middle_is_marked_and_the_letters_around_it_are_read() -> Tested<()> {
    let cases: [(u32, &[u8], &str); 4] = [
        (932, b"\x93\xFA\x96\x20\x93\xFA", "日\u{fffd} 日"),
        (936, b"\xD6\xD0\xFF\xD6\xD0", "中\u{fffd}中"),
        (949, b"\xC7\xD1\xC7\x20\xB1\xDB", "한\u{fffd} 글"),
        (950, b"\xA4\xA4\xA4\x20\xA4\xE5", "中\u{fffd} 文"),
    ];
    for (page, bytes, text) in cases {
        let read = read_outlook(subjected(page, bytes).build()?)?;
        assert_eq!(read, [letter("", vec![field("subject", text)], vec![piece(Kind::Heading(1), text)])], "{page}");
    }
    Ok(())
}

#[test]
fn every_page_of_one_byte_shows_the_letters_of_its_table() -> Tested<()> {
    let bytes = joined(0x80..=0xFF_u8, |byte| format!("\\'{byte:02x}"));
    let mut tables = Vec::new();
    for page in ONE_BYTE_PAGES {
        let read = convert("note.rtf", format!("{{\\rtf1\\ansicpg{page} {bytes}|}}").into_bytes())?;
        let letters = &read.first().ok_or("a paragraph")?.text;
        tables.push(format!("{page} {}\n", letters.escape_debug()));
    }
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "one-byte-pages.txt", &tables.concat());
    Ok(())
}
