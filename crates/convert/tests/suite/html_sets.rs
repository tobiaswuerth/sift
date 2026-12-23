use sift_proto::block::Piece;

use crate::html_text::prose;
use crate::mail_build::{letter, noted_page, paragraph, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, number};
use crate::office::{Tested, convert};

const MESSAGE_PAGE: u16 = 0x3FFD;

struct Stated {
    declaration: &'static str,
    bytes: &'static [u8],
    text: &'static str,
}

const STATED: &[Stated] = &[
    Stated { declaration: "<meta charset=windows-1251>", bytes: b"\xCF\xF0\xE8", text: "При" },
    Stated { declaration: "<meta charset=\"ISO-8859-2\">", bytes: b"\xB9\xF8", text: "šř" },
    Stated { declaration: "<meta charset=Shift_JIS>", bytes: b"\x93\xFA\x96\x7B", text: "日本" },
    Stated { declaration: "<meta charset=cp850>", bytes: b"Caf\x82", text: "Café" },
    Stated {
        declaration: "<meta http-equiv=Content-Type content='text/html; charset=gb2312'>",
        bytes: b"\xD6\xD0",
        text: "中",
    },
    Stated { declaration: "<meta charset=x-harbour>", bytes: b"Caf\xE9", text: "Café" },
    Stated { declaration: "<meta charset=utf-16>", bytes: b"Caf\xE9", text: "Café" },
    Stated { declaration: "<meta charset=windows-1251>", bytes: "Café".as_bytes(), text: "Café" },
    Stated { declaration: "", bytes: b"Caf\xE9", text: "Café" },
    Stated { declaration: "<meta charset=utf-8>", bytes: b"Caf\xE9 \xE0 la mer", text: "Café à la mer" },
    Stated {
        declaration: "<meta charset=utf-8>",
        bytes: b"Caf\xC3\xA9 \xC3\xA0 la m\xE8re",
        text: "Café à la m\u{fffd}re",
    },
];

fn page(stated: &Stated) -> Vec<u8> {
    [stated.declaration.as_bytes(), b"<p>", stated.bytes, b"</p>"].concat()
}

fn webbed(strings: u64, body: &[u8]) -> Tested<Vec<sift_proto::readout::Readout>> {
    read_outlook(bare(&[number(MESSAGE_PAGE, strings)]).binary("", BODY_HTML, body).build()?)
}

#[test]
fn a_web_page_is_read_in_the_set_it_names_unless_it_is_utf8() -> Tested<()> {
    for stated in STATED {
        assert_eq!(convert("page.html", page(stated))?, [prose(stated.text)], "{}", stated.declaration);
    }
    Ok(())
}

#[test]
fn a_web_page_in_an_unread_set_is_refused_with_the_set_named_and_its_english_is_read() -> Tested<()> {
    for label in ["euc-tw", "iso-2022-kr", "cp1361"] {
        let foreign = format!("<meta charset={label}><p>").into_bytes();
        let said = convert("page.html", [&foreign[..], b"\x0E\xC4\xE3</p>"].concat()).err().ok_or("a refusal")?;
        let expected = format!("is written in the character set {label}, which is not read: save it in UTF-8");
        assert_eq!(said.to_string(), expected);
        let read: Vec<Piece> = convert("page.html", [&foreign[..], b"High tide</p>"].concat())?;
        assert_eq!(read, [prose("High tide")], "{label}");
    }
    Ok(())
}

#[test]
fn an_outlook_web_body_without_a_page_is_read_in_the_set_it_names_and_else_in_the_page_of_the_strings() -> Tested<()> {
    for stated in STATED.iter().filter(|stated| !stated.text.starts_with("Caf")) {
        assert_eq!(webbed(1252, &page(stated))?, [letter("", Vec::new(), vec![paragraph(stated.text)])]);
    }
    assert_eq!(webbed(1251, b"<p>\xCF\xF0\xE8</p>")?, [letter("", Vec::new(), vec![paragraph("При")])]);
    assert_eq!(webbed(1361, b"<p>\xD0\x65</p>")?, [letter("", Vec::new(), vec![noted_page("text", 1361)])]);
    Ok(())
}
