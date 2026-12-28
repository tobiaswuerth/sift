use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;

use crate::mail_build::{
    eml, field, headed, letter, mixed, paragraph, piece, read_mail, standard, standard_fields, standard_head,
};
use crate::mail_parts::item;
use crate::office::{Tested, read_sent};
use crate::zipped::raw;

const NAME_IN_TAIWANESE: &str = "=?EUC-TW?B?1tDOxA==?=";
const LETTER_ALSO_VALID_AS_UTF8: &str = "=?EUC-TW?B?xKM=?=";
const BEYOND_THE_DECLARATION: usize = 4 << 10;

fn noted(what: &str, set: &str) -> Piece {
    paragraph(&format!(
        "The {what} of this message is written in the character set {set}, which is not read: open the message in a \
         mail program to read it"
    ))
}

fn written(kind: &str, text: &[u8]) -> Vec<u8> {
    let head = headed(&[("Content-Type", kind), ("Content-Transfer-Encoding", "8bit")]);
    [eml(&head, ""), text.to_vec()].concat()
}

fn body(kind: &str, text: &[u8]) -> Tested<Vec<Piece>> {
    let read = read_mail(written(kind, text))?;
    let head = standard("", Vec::new());
    let expected = read.first().ok_or("a message")?;
    assert_eq!(expected.fields, head.fields);
    let sift_proto::readout::Body::Blocks(pieces) = &expected.body else { return Err("a body of blocks".into()) };
    Ok(pieces.iter().skip(standard_head().len()).cloned().collect())
}

#[test]
fn a_text_in_an_unread_set_is_replaced_by_a_note_that_names_the_set() -> Tested<()> {
    assert_eq!(body("text/plain; charset=euc-tw", b"It\xA1\xAFs dawn.")?, [noted("text", "euc-tw")]);
    assert_eq!(body("text/plain; charset=x-harbour", b"D\xE4mmerung")?, [noted("text", "x-harbour")]);
    Ok(())
}

#[test]
fn a_long_name_of_a_set_is_cut_in_the_note() -> Tested<()> {
    let label = "x".repeat(100);
    let read = body(&format!("text/plain; charset={label}"), b"\xE4")?;
    assert_eq!(read, [noted("text", &"x".repeat(45))]);
    Ok(())
}

#[test]
fn english_under_any_name_of_an_unread_set_is_read() -> Tested<()> {
    for label in ["gb2312", "cp932", "ks_c_5601", "euc-tw", "hz-gb-2312", "iso-2022-jp", "iso-2022-kr", "x-harbour"] {
        assert_eq!(body(&format!("text/plain; charset={label}"), b"High tide")?, [paragraph("High tide")], "{label}");
    }
    Ok(())
}

#[test]
fn letters_shifted_in_are_noted_under_each_set_that_shifts() -> Tested<()> {
    let cases: [(&str, &[u8]); 4] = [
        ("iso-2022-cn", b"\x1B$)A\x0EVP\x0F"),
        ("iso-2022-kr", b"\x1B$)C\x0EGQ\x0F"),
        ("hz-gb-2312", b"~{VPND~}"),
        ("x-harbour", b"\x1B$BF|K\\\x1B(B"),
    ];
    for (label, text) in cases {
        assert_eq!(body(&format!("text/plain; charset={label}"), text)?, [noted("text", label)], "{label}");
    }
    Ok(())
}

#[test]
fn a_set_that_sift_has_a_table_for_is_read_under_its_other_names() -> Tested<()> {
    for label in ["cp866", "ibm866", "CP866"] {
        assert_eq!(body(&format!("text/plain; charset={label}"), b"\x8F\xE0\xA8")?, [paragraph("При")], "{label}");
    }
    for label in ["cp437", "IBM437"] {
        assert_eq!(body(&format!("text/plain; charset={label}"), b"Caf\x82")?, [paragraph("Café")], "{label}");
    }
    Ok(())
}

#[test]
fn utf8_under_a_name_that_no_one_knows_is_read() -> Tested<()> {
    assert_eq!(body("text/plain; charset=x-harbour", "Café".as_bytes())?, [paragraph("Café")]);
    Ok(())
}

#[test]
fn a_web_body_is_read_in_the_set_that_it_alone_names() -> Tested<()> {
    let forms: [&[u8]; 4] = [
        b"<meta charset=''><meta charset=' windows-1251 '><p>\xCF\xF0\xE8</p>",
        b"<meta charset=windows-1251><p>\xCF\xF0\xE8</p>",
        b"<meta charset=\"windows-1251\"/><p>\xCF\xF0\xE8</p>",
        b"<meta http-equiv=Content-Type content='text/html; Charset=windows-1251; x'><p>\xCF\xF0\xE8</p>",
    ];
    for form in forms {
        assert_eq!(body("text/html", form)?, [paragraph("При")]);
    }
    Ok(())
}

#[test]
fn the_set_of_the_part_wins_over_the_one_its_web_body_names() -> Tested<()> {
    let page = b"<meta charset=shift_jis><p>\xCF\xF0\xE8</p>";
    assert_eq!(body("text/html; charset=windows-1251", page)?, [paragraph("При")]);
    Ok(())
}

#[test]
fn a_web_body_of_utf8_is_read_as_such_whatever_it_names() -> Tested<()> {
    for named in ["windows-1251", "shift_jis", "utf-16"] {
        let page = format!("<meta charset={named}><p>Café</p>");
        assert_eq!(body("text/html", page.as_bytes())?, [paragraph("Café")], "{named}");
        let plain = format!("<meta charset={named}><p>Tide</p>");
        assert_eq!(body("text/html", plain.as_bytes())?, [paragraph("Tide")], "{named}");
    }
    Ok(())
}

#[test]
fn a_web_body_that_names_a_set_with_shifted_letters_is_noted() -> Tested<()> {
    let page = b"<meta charset=iso-2022-kr><p>\x1B$)C\x0EGQ\x0F</p>";
    assert_eq!(body("text/html", page)?, [noted("text", "iso-2022-kr")]);
    Ok(())
}

#[test]
fn a_set_named_late_in_a_web_body_is_not_looked_for() -> Tested<()> {
    let page = [" ".repeat(BEYOND_THE_DECLARATION).as_bytes(), b"<meta charset=windows-1251><p>\xCF</p>"].concat();
    assert_eq!(body("text/html", &page)?, [paragraph("Ï")]);
    Ok(())
}

#[test]
fn a_subject_and_names_in_an_unread_set_are_left_out_and_noted() -> Tested<()> {
    for coded in [NAME_IN_TAIWANESE, LETTER_ALSO_VALID_AS_UTF8] {
        let party = format!("{coded} <mara@example.org>");
        let message = eml(&[("Subject", coded), ("From", &party), ("To", "Tomas Reed <tomas@example.com>")], "Words.");
        let fields = vec![field("from", "mara@example.org"), field("to", "tomas@example.com")];
        let pieces = vec![
            paragraph("From: mara@example.org\nTo: Tomas Reed <tomas@example.com>"),
            noted("subject", "EUC-TW"),
            noted("name of a sender or recipient", "EUC-TW"),
            paragraph("Words."),
        ];
        assert_eq!(read_mail(message)?, [letter("", fields, pieces)]);
    }
    Ok(())
}

#[test]
fn an_english_subject_in_an_unread_set_and_a_foreign_one_in_a_read_set_are_kept() -> Tested<()> {
    let cases = [("=?EUC-TW?B?SGFyYm9yIHBsYW4=?=", "Harbor plan"), ("=?ISO-8859-1?Q?Caf=E9?=", "Café")];
    for (coded, subject) in cases {
        let read = read_mail(eml(&[("Subject", coded)], "Words."))?;
        assert_eq!(read.first().map(|own| own.fields.clone()), Some(vec![field("subject", subject)]));
    }
    Ok(())
}

#[test]
fn an_attachment_whose_name_is_in_an_unread_set_is_read_under_its_number() -> Tested<()> {
    let coded = format!("filename=\"{NAME_IN_TAIWANESE}.txt\"");
    for name in [coded.as_str(), "filename*=euc-tw''%D6%D0.txt"] {
        let part = format!("Content-Type: application/x\r\nContent-Disposition: attachment; {name}\r\n\r\nTide\r\n");
        let read = read_mail(mixed("outer", &headed(&[]), "Words.", &[part]))?;
        let set = if name == coded { "EUC-TW" } else { "euc-tw" };
        let rest = vec![noted("name of an attachment", set), paragraph("Words."), item("part-1.txt")];
        assert_eq!(read, [standard("", rest), raw("part-1.txt", b"Tide")], "{name}");
    }
    Ok(())
}

#[test]
fn the_fields_beside_an_unread_text_are_those_of_the_message() -> Tested<()> {
    let read = read_mail(written("text/plain; charset=euc-tw", b"\xA4\xA4"))?;
    assert_eq!(read, [letter("", standard_fields(), [standard_head(), vec![noted("text", "euc-tw")]].concat())]);
    Ok(())
}

#[test]
fn a_saved_page_in_an_unread_set_is_refused_with_the_set_named() -> Tested<()> {
    let page = Sent::Bytes(written("text/html; charset=euc-tw", b"<p>\xD6\xD0</p>"));
    let said = read_sent("page.mht", page).err().ok_or("a refusal")?.to_string();
    assert_eq!(said, "is written in the character set euc-tw, which is not read: save it in UTF-8");
    Ok(())
}

#[test]
fn two_names_in_unread_sets_are_noted_once_and_a_plain_one_beside_them_is_kept() -> Tested<()> {
    let to = format!(
        "{NAME_IN_TAIWANESE} <a@example.org>, =?iso-2022-cn?B?GyQpQQ5WUA8=?= <b@example.org>, Tomas Reed <c@example.org>"
    );
    let read = read_mail(eml(&[("To", &to)], "Words."))?;
    let fields = vec![field("to", "a@example.org"), field("to", "b@example.org"), field("to", "c@example.org")];
    let pieces = vec![
        paragraph("To: a@example.org, b@example.org, Tomas Reed <c@example.org>"),
        noted("name of a sender or recipient", "EUC-TW"),
        paragraph("Words."),
    ];
    assert_eq!(read, [letter("", fields, pieces)]);
    Ok(())
}

#[test]
fn a_name_in_a_read_set_beside_one_in_an_unread_set_is_kept() -> Tested<()> {
    for foreign in [NAME_IN_TAIWANESE, LETTER_ALSO_VALID_AS_UTF8] {
        let to = format!("=?UTF-8?Q?J=C3=BCrg?= <a@example.org>, {foreign} <b@example.org>, Žofie <c@example.org>");
        let read = read_mail(eml(&[("To", &to)], "Words."))?;
        let fields = vec![field("to", "a@example.org"), field("to", "b@example.org"), field("to", "c@example.org")];
        let pieces = vec![
            paragraph("To: Jürg <a@example.org>, b@example.org, Žofie <c@example.org>"),
            noted("name of a sender or recipient", "EUC-TW"),
            paragraph("Words."),
        ];
        assert_eq!(read, [letter("", fields, pieces)]);
    }
    Ok(())
}

#[test]
fn an_attachment_name_that_an_unread_set_makes_look_like_utf8_is_noted() -> Tested<()> {
    for name in [format!("filename=\"{LETTER_ALSO_VALID_AS_UTF8}.txt\""), "filename*=EUC-TW''%C4%A3.txt".to_owned()] {
        let part = format!("Content-Type: application/x\r\nContent-Disposition: attachment; {name}\r\n\r\nTide\r\n");
        let read = read_mail(mixed("outer", &headed(&[]), "Words.", &[part]))?;
        let rest = vec![noted("name of an attachment", "EUC-TW"), paragraph("Words."), item("part-1.txt")];
        assert_eq!(read, [standard("", rest), raw("part-1.txt", b"Tide")], "{name}");
    }
    Ok(())
}

#[test]
fn a_text_in_an_unknown_set_that_is_no_utf8_is_noted_and_a_web_body_too() -> Tested<()> {
    for kind in ["text/plain; charset=x-harbour", "text/html; charset=x-harbour"] {
        assert_eq!(body(kind, b"Caf\xE9 am Hafen")?, [noted("text", "x-harbour")], "{kind}");
    }
    Ok(())
}

#[test]
fn a_subject_in_a_set_that_only_a_text_is_read_in_or_with_shifted_letters_is_noted() -> Tested<()> {
    for (coded, set) in [("=?cp437?Q?Caf=82?=", "cp437"), ("=?iso-2022-kr?B?GyQpQw5HUQ8=?=", "iso-2022-kr")] {
        let read = read_mail(eml(&[("Subject", coded)], "Words."))?;
        assert_eq!(read, [letter("", Vec::new(), vec![noted("subject", set), paragraph("Words.")])]);
    }
    Ok(())
}

#[test]
fn a_subject_that_only_looks_coded_is_kept() -> Tested<()> {
    let message = [b"Subject: =?? Caf\xE9 =?a b?\r\n".as_slice(), b"From: mara@example.org\r\n\r\nWords."].concat();
    let read = read_mail(message)?;
    let subject = read.first().and_then(|own| own.fields.first()).map(|field| field.value.clone());
    assert_eq!(subject.as_deref(), Some("=?? Caf\u{fffd} =?a b?"));
    Ok(())
}

#[test]
fn a_set_that_another_element_names_is_not_the_one_of_the_web_body() -> Tested<()> {
    assert_eq!(body("text/html", b"<link charset=windows-1251><p>\xCF</p>")?, [paragraph("Ï")]);
    Ok(())
}

#[test]
fn an_ending_that_is_no_plain_extension_gives_way_to_the_kind_of_the_part() -> Tested<()> {
    for (ending, name) in
        [(".12345678", "part-1.12345678"), (".123456789", "part-1.txt"), (".", "part-1.txt"), (".t~t", "part-1.txt")]
    {
        let named = format!("Content-Disposition: attachment; filename=\"{NAME_IN_TAIWANESE}{ending}\"");
        let part = format!("Content-Type: text/plain\r\n{named}\r\n\r\nTide\r\n");
        let read = read_mail(mixed("outer", &headed(&[]), "Words.", &[part]))?;
        let rest = vec![noted("name of an attachment", "EUC-TW"), paragraph("Words."), item(name)];
        assert_eq!(read.first(), Some(&standard("", rest)), "{ending}");
    }
    Ok(())
}

#[test]
fn a_text_in_letters_that_its_writer_defined_is_noted_and_english_or_utf8_in_it_is_read() -> Tested<()> {
    let kind = "text/plain; charset=x-user-defined";
    assert_eq!(body(kind, b"Caf\xE9")?, [noted("text", "x-user-defined")]);
    assert_eq!(body(kind, b"High tide")?, [paragraph("High tide")]);
    assert_eq!(body(kind, "Café".as_bytes())?, [paragraph("Café")]);
    Ok(())
}

#[test]
fn utf8_named_by_its_page_is_read_in_a_text_and_in_a_subject() -> Tested<()> {
    for label in ["cp65001", "windows-65001"] {
        assert_eq!(body(&format!("text/plain; charset={label}"), "Café".as_bytes())?, [paragraph("Café")], "{label}");
        let read = read_mail(eml(&[("Subject", &format!("=?{label}?Q?Caf=C3=A9?="))], "Words."))?;
        assert_eq!(
            read,
            [letter("", vec![field("subject", "Café")], vec![piece(Kind::Heading(1), "Café"), paragraph("Words.")])],
            "{label}"
        );
    }
    Ok(())
}

#[test]
fn a_subject_in_a_set_that_no_one_knows_is_noted_unless_it_is_utf8() -> Tested<()> {
    let read = read_mail(eml(&[("Subject", "=?x-harbour?Q?Caf=E9?=")], "Words."))?;
    assert_eq!(read, [letter("", Vec::new(), vec![noted("subject", "x-harbour"), paragraph("Words.")])]);
    let kept = read_mail(eml(&[("Subject", "=?x-harbour?Q?Caf=C3=A9?=")], "Words."))?;
    assert_eq!(
        kept,
        [letter("", vec![field("subject", "Café")], vec![piece(Kind::Heading(1), "Café"), paragraph("Words.")])]
    );
    Ok(())
}

#[test]
fn a_sound_name_that_holds_a_letter_of_an_unread_one_is_kept() -> Tested<()> {
    for sound in ["Reģis Žagars", "ģertrude Quill", "Mara Haģ"] {
        let to = format!("{LETTER_ALSO_VALID_AS_UTF8} <a@example.org>, {sound} <b@example.org>");
        let read = read_mail(eml(&[("To", &to)], "Words."))?;
        let pieces = vec![
            paragraph(&format!("To: a@example.org, {sound} <b@example.org>")),
            noted("name of a sender or recipient", "EUC-TW"),
            paragraph("Words."),
        ];
        assert_eq!(read, [letter("", vec![field("to", "a@example.org"), field("to", "b@example.org")], pieces)]);
    }
    Ok(())
}

#[test]
fn an_unread_name_in_several_coded_words_or_beside_plain_ones_is_noted() -> Tested<()> {
    let names = [
        format!("{LETTER_ALSO_VALID_AS_UTF8} {LETTER_ALSO_VALID_AS_UTF8}"),
        format!("{LETTER_ALSO_VALID_AS_UTF8}{LETTER_ALSO_VALID_AS_UTF8}"),
        format!("{LETTER_ALSO_VALID_AS_UTF8}\r\n =?EUC-TW?B?xKM=?= =?UTF-8?Q?J=C3=BCrg?="),
        format!("Mara {LETTER_ALSO_VALID_AS_UTF8}"),
        format!("{LETTER_ALSO_VALID_AS_UTF8} Quill"),
        "=?EUC-TW?Q?=C4=A3?b?=".to_owned(),
        format!("=?EUC-TW?Q?=C4=A3?b?= {LETTER_ALSO_VALID_AS_UTF8}"),
    ];
    for name in names {
        let read = read_mail(eml(&[("To", &format!("{name} <a@example.org>"))], "Words."))?;
        let pieces =
            vec![paragraph("To: a@example.org"), noted("name of a sender or recipient", "EUC-TW"), paragraph("Words.")];
        assert_eq!(read, [letter("", vec![field("to", "a@example.org")], pieces)], "{name}");
    }
    Ok(())
}

#[test]
fn a_coded_word_that_is_none_is_shown_as_written_and_the_one_inside_it_is_noted() -> Tested<()> {
    let read = read_mail(eml(&[("Subject", "=?EUC-TW?Q?=C4=A3=?b?=")], "Words."))?;
    let shown = "=?EUC-TW?Q?=C4=A3=?b?=";
    let pieces = vec![piece(Kind::Heading(1), shown), paragraph("Words.")];
    assert_eq!(read, [letter("", vec![field("subject", shown)], pieces)]);
    let within = read_mail(eml(&[("Subject", "=?EUC-TW?Q?a=?EUC-TW?B?xKM=?=")], "Words."))?;
    assert_eq!(within, [letter("", Vec::new(), vec![noted("subject", "EUC-TW"), paragraph("Words.")])]);
    Ok(())
}

#[test]
fn a_text_that_names_no_set_is_read_as_utf_8_or_else_as_western() -> Tested<()> {
    for kind in ["text/plain", "text/plain; charset=", "text/plain; format=flowed"] {
        assert_eq!(body(kind, b"Caf\xE9 \x80 5, \x93open\x94")?, [paragraph("Café € 5, “open”")], "{kind}");
        assert_eq!(body(kind, "Café € 5, “open”".as_bytes())?, [paragraph("Café € 5, “open”")], "{kind}");
        assert_eq!(body(kind, b"Harbor")?, [paragraph("Harbor")], "{kind}");
        assert_eq!(body(kind, b"")?, [], "{kind}");
    }
    assert_eq!(body("text/html", b"<p>Caf\xE9</p>")?, [paragraph("Café")]);
    assert_eq!(body("text/html", "<p>Café</p>".as_bytes())?, [paragraph("Café")]);
    Ok(())
}

#[test]
fn an_ending_of_up_to_eight_letters_is_kept_from_a_name_in_an_unread_set() -> Tested<()> {
    for (ending, name) in [("markdown", "part-1.markdown"), ("markdowns", "part-1")] {
        let part = format!(
            "Content-Type: application/x\r\nContent-Disposition: attachment; \
             filename=\"{NAME_IN_TAIWANESE}.{ending}\"\r\n\r\nTide\r\n"
        );
        let read = read_mail(mixed("outer", &headed(&[]), "Words.", &[part]))?;
        let rest = vec![noted("name of an attachment", "EUC-TW"), paragraph("Words."), item(name)];
        assert_eq!(read.first(), Some(&standard("", rest)), "{ending}");
    }
    Ok(())
}
