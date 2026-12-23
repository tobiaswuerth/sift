use sift_proto::readout::Body;

use crate::html_text::prose;
use crate::mail_build::{eml, read_mail, read_outlook};
use crate::mail_msg::bare;
use crate::msg_build::{BODY_HTML, SUBJECT};
use crate::office::{Tested, convert};

struct Unstated {
    bytes: &'static [u8],
    text: &'static str,
}

const UNSTATED: &[Unstated] = &[
    Unstated { bytes: b"Harbor plan", text: "Harbor plan" },
    Unstated { bytes: "Café à la mère".as_bytes(), text: "Café à la mère" },
    Unstated { bytes: b"Caf\xE9 \xE0 la m\xE8re", text: "Café à la mère" },
    Unstated { bytes: b"\x935 \x80\x94", text: "“5 €”" },
    Unstated { bytes: b"Caf\xC3\xA9 \xC3\xA0 la m\xE8re", text: "Café à la m\u{fffd}re" },
    Unstated { bytes: b"Caf\xC3\xA9 et m\xE8re", text: "Café et m\u{fffd}re" },
    Unstated { bytes: b"Caf\xC3\xA9 \xE0 la m\xE8re", text: "CafÃ© à la mère" },
];

fn said(bytes: Vec<u8>) -> Tested<String> {
    let read = read_mail(bytes)?;
    let Body::Blocks(pieces) = &read.first().ok_or("a message")?.body else { return Err("a body of blocks".into()) };
    Ok(pieces.last().ok_or("a text")?.text.clone())
}

fn titled(bytes: Vec<u8>) -> Tested<String> {
    let read = read_outlook(bytes)?;
    let fields = &read.first().ok_or("a message")?.fields;
    Ok(fields.iter().find(|field| field.name == "subject").ok_or("a subject")?.value.clone())
}

#[test]
fn a_page_and_a_log_that_name_no_set_are_judged_by_the_most_of_their_letters() -> Tested<()> {
    for Unstated { bytes, text } in UNSTATED {
        let page = [b"<p>", *bytes, b"</p>"].concat();
        let saved = [&eml(&[("Content-Type", "text/html")], "")[..], &page].concat();
        assert_eq!(convert("page.html", page)?, [prose(text)]);
        assert_eq!(convert("page.mht", saved)?, [prose(text)]);
        assert_eq!(convert("tides.log", bytes.to_vec())?, [prose(text)]);
    }
    Ok(())
}

#[test]
fn a_message_that_names_no_set_is_judged_by_the_most_of_its_letters() -> Tested<()> {
    for Unstated { bytes, text } in UNSTATED {
        for kind in ["text/plain", "text/html"] {
            let message = [&eml(&[("Content-Type", kind)], "")[..], bytes].concat();
            assert_eq!(said(message)?, *text, "{kind}");
        }
        assert_eq!(titled(bare(&[]).narrow("", SUBJECT, bytes).build()?)?, *text);
        let read = read_outlook(bare(&[]).binary("", BODY_HTML, bytes).build()?)?;
        assert_eq!(read.first().map(|own| own.body.clone()), Some(Body::Blocks(vec![prose(text)])));
    }
    Ok(())
}

#[test]
fn a_byte_order_mark_is_no_letter_of_a_text_that_names_no_set() -> Tested<()> {
    let marked = "\u{feff}Café".as_bytes();
    assert_eq!(convert("tides.log", marked.to_vec())?, [prose("Café")]);
    assert_eq!(said([&eml(&[("Content-Type", "text/plain")], "")[..], marked].concat())?, "Café");
    assert_eq!(titled(bare(&[]).narrow("", SUBJECT, marked).build()?)?, "Café");
    for unit in [u16::to_le_bytes, u16::to_be_bytes] {
        let paired: Vec<u8> = "\u{feff}Café".encode_utf16().flat_map(unit).collect();
        assert_eq!(convert("tides.log", paired)?, [prose("Café")]);
    }
    Ok(())
}
