use std::iter::once;

use sift_proto::readout::Readout;

use crate::mail_build::{attached, eml, headed, inlined, paragraph, read_mail, read_outlook, standard, unnamed};
use crate::mail_parts::item;
use crate::msg_build::{BODY_HTML, Fixed, Msg, PART_HEADER, TOP_HEADER, attachment_at, number, standard_msg, texts};
use crate::office::{Tested, joined};
use crate::picture_kit::{Bitmap, gray_page, inner_picture, tiff_of, unhexed, without_text};
use crate::picture_samples::PNG;
use crate::zipped::{refused, sourced};

const LOGO: &str = "logo@harbor.example";
const CONTENT_ID: u16 = 0x3712;
const FLAGS: u16 = 0x3714;
const HIDDEN: u16 = 0x7FFE;
const BOOLEAN: u16 = 0x000B;

fn paged(page: &str, parts: &[String]) -> Vec<u8> {
    let first = format!("Content-Type: text/html\r\n\r\n{page}\r\n");
    let all = [&[first], parts].concat();
    let body = joined(&all, |part| format!("--leaf\r\n{part}"));
    eml(&headed(&[("Content-Type", "multipart/related; boundary=\"leaf\"")]), &format!("{body}--leaf--\r\n"))
}

fn identified(id: &str, part: &str) -> String {
    format!("Content-ID: <{id}>\r\n{part}")
}

fn picture(width: i32, height: i32) -> Tested<Vec<u8>> {
    Bitmap::plain(width, height, 24, Vec::new()).bytes()
}

fn told(items: &[&str], documents: &[Readout]) -> Vec<Readout> {
    let listed = items.iter().map(|name| item(name)).collect();
    let letter = standard("", [vec![paragraph("Ferries leave at dawn.")], listed].concat());
    once(letter).chain(documents.iter().cloned()).collect()
}

fn showing(named: &str) -> String {
    format!("<p>Ferries <img src=\"{named}\"> leave at dawn.</p>")
}

fn shown(named: &str, bytes: &[u8]) -> Tested<Vec<Readout>> {
    read_mail(paged(&showing(named), &[identified(LOGO, &inlined("logo.png", "image/png", bytes))]))
}

#[test]
fn a_small_picture_in_the_text_of_a_mail_is_a_line_of_its_list_and_an_attached_one_a_document() -> Tested<()> {
    let small = unhexed(PNG)?;
    let logo = identified(LOGO, &inlined("logo.png", "image/png", &small));
    let quay = identified("quay@harbor.example", &attached("quay.png", "image/png", &small));
    let read = read_mail(paged(&showing("cid:logo@harbor.example"), &[logo, quay]))?;
    assert_eq!(read, told(&["logo.png", "quay.png"], &[inner_picture("quay.png", &small)]));
    Ok(())
}

#[test]
fn a_picture_its_mail_calls_an_attachment_is_a_document_whatever_the_page_names() -> Tested<()> {
    let small = unhexed(PNG)?;
    let page = showing("cid:logo@harbor.example");
    let read = |part: String| read_mail(paged(&page, &[identified(LOGO, &part)]));
    let own = [inner_picture("logo.png", &small)];
    let (shown, whole) = (told(&["logo.png"], &[]), told(&["logo.png"], &own));
    let called = |disposition: &str| inlined("logo.png", "image/png", &small).replace("inline", disposition);
    assert_eq!(read(attached("logo.png", "image/png", &small))?, whole);
    assert_eq!(read(called("ATTACHMENT"))?, whole);
    assert_eq!(read(called("inline"))?, shown);
    let line = "Content-Disposition: inline; filename=\"logo.png\"\r\n";
    assert_eq!(read(called("inline").replace(line, ""))?, shown);
    Ok(())
}

#[test]
fn the_host_of_a_content_id_is_compared_without_its_case_and_what_stands_before_it_with_it() -> Tested<()> {
    let part = inlined("logo.png", "image/png", &picture(1, 1)?);
    let count = |header: &str, page: &str| -> Tested<usize> {
        Ok(read_mail(paged(&showing(&format!("cid:{page}")), &[identified(header, &part)]))?.len())
    };
    assert_eq!(count("Case@x.example", "Case@X.example")?, 1);
    assert_eq!(count("Case@X.EXAMPLE", "Case@x.example")?, 1);
    assert_eq!(count("a@B@X.example", "a@B@x.example")?, 1);
    assert_eq!(count("a@B@x.example", "a@b@x.example")?, 2);
    assert_eq!(count("case@x.example", "Case@x.example")?, 2);
    assert_eq!(count("Image001", "Image001")?, 1);
    assert_eq!(count("Image001", "image001")?, 2);
    Ok(())
}

#[test]
fn a_picture_in_the_text_is_a_document_from_two_hundred_pixels_on_each_side() -> Tested<()> {
    for (width, height, read) in [(200, 200, true), (199, 200, false), (200, 199, false), (4_000, 40, false)] {
        let bytes = picture(width, height)?;
        let documents: Vec<Readout> = read.then(|| inner_picture("logo.png", &bytes)).into_iter().collect();
        let found = shown("cid:logo@harbor.example", &bytes)?;
        assert_eq!(found, told(&["logo.png"], &documents), "{width} x {height}");
    }
    Ok(())
}

#[test]
fn the_first_page_of_a_tiff_in_the_text_decides_whether_it_is_read() -> Tested<()> {
    let page = |width| gray_page(width, 200, Vec::new());
    for (widths, read) in [([199, 200], false), ([200, 199], true)] {
        let pages = tiff_of(&widths.into_iter().map(page).collect::<Tested<Vec<_>>>()?)?;
        let documents: Vec<Readout> = read.then(|| sourced(without_text("logo.png", 2), &pages)).into_iter().collect();
        assert_eq!(shown("cid:logo@harbor.example", &pages)?, told(&["logo.png"], &documents), "{widths:?}");
    }
    Ok(())
}

#[test]
fn of_a_page_that_names_pictures_without_end_the_first_16384_names_are_heard() -> Tested<()> {
    let small = picture(1, 1)?;
    for (before, documents) in [(16_383, &[][..]), (16_384, &[inner_picture("logo.png", &small)])] {
        let others = joined(0..before, |number| format!("<img src=\"cid:{number}\">"));
        let page = format!("<p>Ferries leave at dawn.</p>{others}<img src=\"cid:{LOGO}\">");
        let read = read_mail(paged(&page, &[identified(LOGO, &inlined("logo.png", "image/png", &small))]))?;
        assert_eq!(read, told(&["logo.png"], documents), "{before}");
    }
    Ok(())
}

#[test]
fn a_page_names_a_picture_in_every_form_an_address_may_take() -> Tested<()> {
    let small = picture(1, 1)?;
    let named = |page: &str| -> Tested<bool> {
        let read = read_mail(paged(page, &[identified(LOGO, &inlined("logo.png", "image/png", &small))]))?;
        Ok(read.len() == 1)
    };
    for address in [
        "cid:logo@harbor.example",
        "cid:logo%40harbor.example",
        "CID:logo%40harbor%2Eexample",
        "cid:logo@Harbor.Example",
        "cid:logo%40HARBOR.example",
    ] {
        assert!(named(&format!("<img src=\"{address}\">"))?, "{address}");
        assert!(named(&format!("<img src='{address}'>"))?, "{address}");
        assert!(named(&format!("<img src={address}>"))?, "{address}");
        assert!(named(&format!("<img src={address} width=1>"))?, "{address}");
        assert!(named(&format!("<p style=\"background: url({address})\">a</p>"))?, "{address}");
    }
    for other in [
        "cid:logo@harbor.example.org",
        "cid:Logo@harbor.example",
        "cid:logo",
        "logo@harbor.example",
        "acid:",
        "cid:",
        "cid:%4",
        "cid:%zz",
    ] {
        assert!(!named(&format!("<img src=\"{other}\">"))?, "{other}");
    }
    Ok(())
}

#[test]
fn a_picture_in_the_text_whose_size_nobody_can_tell_is_named_with_the_reason() -> Tested<()> {
    let unread = "is no picture of a format sift reads: PNG, JPEG, GIF, WebP, TIFF or BMP";
    let found = shown("cid:logo@harbor.example", b"torn")?;
    assert_eq!(found, [told(&["logo.png"], &[]), vec![refused("logo.png", unread)]].concat());
    Ok(())
}

#[test]
fn a_picture_without_a_name_is_named_by_what_it_says_it_is() -> Tested<()> {
    let kinds = ["png", "jpeg", "gif", "webp", "tiff", "bmp"];
    let bytes = picture(1, 1)?;
    let parts = kinds.map(|kind| unnamed(&format!("image/{kind}"), &bytes));
    let names = ["part-1.png", "part-2.jpg", "part-3.gif", "part-4.webp", "part-5.tif", "part-6.bmp"];
    assert_eq!(
        read_mail(paged("<p>Ferries leave at dawn.</p>", &parts))?,
        told(&names, &names.map(|name| inner_picture(name, &bytes)))
    );
    Ok(())
}

#[test]
fn an_outlook_message_tells_by_its_page_or_by_a_mark_which_pictures_it_shows() -> Tested<()> {
    let of = |id: &str, marks: &[Fixed], bytes: &[u8]| {
        let at = attachment_at("", 0);
        let message = standard_msg("", TOP_HEADER)
            .binary("", BODY_HTML, showing("cid:logo@harbor.example").as_bytes())
            .attachment("", 0, &texts("logo.png", bytes))
            .wide(&at, CONTENT_ID, id)
            .fixed(&at, PART_HEADER, marks)
            .build()?;
        read_outlook(message)
    };
    let (small, large) = (picture(199, 200)?, picture(200, 200)?);
    let listed = told(&["logo.png"], &[]);
    let read = |bytes: &[u8]| told(&["logo.png"], &[inner_picture("logo.png", bytes)]);
    let other = "quay@harbor.example";
    let hidden = |value| Fixed { id: HIDDEN, kind: BOOLEAN, value };
    assert_eq!(of(LOGO, &[], &small)?, listed);
    assert_eq!(of(&format!("<{LOGO}>"), &[], &small)?, listed);
    assert_eq!(of(other, &[number(FLAGS, 4)], &small)?, listed);
    assert_eq!(of("", &[hidden(1)], &small)?, listed);
    assert_eq!(of(other, &[number(FLAGS, 3), hidden(0)], &small)?, read(&small));
    assert_eq!(of("", &[], &small)?, read(&small));
    assert_eq!(of("", &[number(FLAGS, 3)], &small)?, read(&small));
    assert_eq!(of(LOGO, &[hidden(0)], &small)?, read(&small));
    assert_eq!(of(LOGO, &[number(FLAGS, 4), hidden(0)], &small)?, read(&small));
    assert_eq!(of("logo@HARBOR.example", &[], &small)?, listed);
    assert_eq!(of(LOGO, &[number(FLAGS, 4), hidden(1)], &large)?, read(&large));
    Ok(())
}

#[test]
fn the_page_of_an_outlook_message_names_its_pictures_however_it_is_stored() -> Tested<()> {
    let page = showing("cid:logo@harbor.example");
    let paired: Vec<u8> = page.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let small = picture(1, 1)?;
    let with = |place: fn(Msg, &[u8]) -> Msg, bytes: &[u8]| {
        let message = standard_msg("", TOP_HEADER).attachment("", 0, &texts("logo.png", &small));
        read_outlook(place(message.wide(&attachment_at("", 0), CONTENT_ID, LOGO), bytes).build()?)
    };
    let listed = told(&["logo.png"], &[]);
    assert_eq!(with(|message, held| message.narrow("", BODY_HTML, held), page.as_bytes())?, listed);
    assert_eq!(with(|message, held| message.binary("", BODY_HTML, held), &paired)?, listed);
    let as_text = |message: Msg, held: &[u8]| message.put("", "__substg1.0_1013001F", held.to_vec());
    assert_eq!(with(as_text, &paired)?, listed);
    assert_eq!(with(as_text, &[paired.as_slice(), b"\0"].concat())?, listed);
    assert_eq!(with(|message, _| message, &[])?, told(&["logo.png"], &[inner_picture("logo.png", &small)]));
    Ok(())
}
