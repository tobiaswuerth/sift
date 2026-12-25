use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};

use crate::mail_build::{field, letter, paragraph, piece, read_outlook, standard};
use crate::msg_build::{
    ADDRESS, BCC, BODY_HTML, BODY_TEXT, CC, DELIVERED, Fixed, Msg, PART_HEADER, Recipient, SENDER_ADDRESS, SENDER_NAME,
    SENDER_SMTP, SENT, SUBJECT, SUBMITTED, TO, TOP_HEADER, number, recipient_at, standard_msg, time,
};
use crate::office::Tested;

const DELIVERED_AT: u64 = 1_773_079_500;

pub(crate) fn bare(entries: &[Fixed]) -> Msg {
    Msg::new().fixed("", TOP_HEADER, entries)
}

fn only(readouts: Vec<Readout>) -> Tested<Readout> {
    let mut all = readouts.into_iter();
    let first = all.next().ok_or("a readout")?;
    assert_eq!(all.len(), 0);
    Ok(first)
}

fn pieces(readout: Readout) -> Tested<Vec<Piece>> {
    match readout.body {
        Body::Blocks(found) => Ok(found),
        other @ (Body::Raw(_) | Body::Refused(_) | Body::Unread(_)) => {
            Err(format!("blocks expected: {other:?}").into())
        }
    }
}

fn values(fields: &[FieldValue], name: &str) -> Vec<String> {
    fields.iter().filter(|found| found.name == name).map(|found| found.value.clone()).collect()
}

fn header_of(readout: Readout) -> Tested<String> {
    let found = pieces(readout)?;
    Ok(found
        .iter()
        .find(|piece| piece.kind == Kind::Paragraph)
        .map(|piece| piece.text.clone())
        .ok_or("a header paragraph")?)
}

#[test]
fn a_message_gives_its_subject_sender_recipient_date_and_body() -> Tested<()> {
    let readout = only(read_outlook(standard_msg("", TOP_HEADER).build()?)?)?;
    assert_eq!(readout, standard("", vec![paragraph("Ferries leave at dawn.")]));
    Ok(())
}

#[test]
fn text_is_cut_at_its_terminating_zero_and_trimmed() -> Tested<()> {
    let bytes = bare(&[]).wide("", SUBJECT, "  Harbor plan \0\0").build()?;
    let readout = only(read_outlook(bytes)?)?;
    assert_eq!(
        readout,
        letter("", vec![field("subject", "Harbor plan")], vec![piece(Kind::Heading(1), "Harbor plan")])
    );
    Ok(())
}

#[test]
fn narrow_text_is_read_as_utf8_when_it_is_and_as_windows_1252_when_it_is_not() -> Tested<()> {
    let utf8 = bare(&[]).narrow("", SUBJECT, "Caf\u{e9} plan".as_bytes()).build()?;
    let western = bare(&[]).narrow("", SUBJECT, b"Caf\xE9 \x80 plan").build()?;
    let subjects: Vec<Vec<String>> = [utf8, western]
        .into_iter()
        .map(|bytes| {
            read_outlook(bytes)
                .map(|readouts| readouts.iter().flat_map(|found| values(&found.fields, "subject")).collect())
        })
        .collect::<Result<_, _>>()?;
    assert_eq!(subjects, [vec!["Caf\u{e9} plan".to_owned()], vec!["Caf\u{e9} \u{20ac} plan".to_owned()]]);
    Ok(())
}

#[test]
fn wide_text_wins_over_narrow_text_of_the_same_property() -> Tested<()> {
    let bytes = bare(&[]).narrow("", SUBJECT, b"Narrow").wide("", SUBJECT, "Wide").build()?;
    assert_eq!(values(&only(read_outlook(bytes)?)?.fields, "subject"), ["Wide"]);
    Ok(())
}

#[test]
fn recipients_are_told_by_their_kind_and_a_blind_copy_is_named_as_one() -> Tested<()> {
    let at = |index| recipient_at("", index);
    let cy = Recipient { name: "Cy Dunn", smtp: "cy@example.net", kind: Some(CC) };
    let hidden = Recipient { name: "Hidden Person", smtp: "hidden@example.net", kind: Some(BCC) };
    let ana = Recipient { name: "Ana Hart", smtp: "ana@example.org", kind: None };
    let ben = Recipient { name: "Ben Cole", smtp: "", kind: Some(0) };
    let bytes = standard_msg("", TOP_HEADER)
        .recipient("", 1, &cy)
        .recipient("", 2, &hidden)
        .recipient("", 3, &ana)
        .recipient("", 4, &ben)
        .wide(&at(4), ADDRESS, "ben@example.com")
        .build()?;
    let readout = only(read_outlook(bytes)?)?;
    assert_eq!(values(&readout.fields, "to"), ["tomas@example.com", "ana@example.org"]);
    assert_eq!(values(&readout.fields, "cc"), ["cy@example.net"]);
    assert_eq!(values(&readout.fields, "bcc"), ["hidden@example.net"]);
    let expected = "From: Mara Quill <mara@example.org>\n\
                    To: Tomas Reed <tomas@example.com>, Ana Hart <ana@example.org>\n\
                    Cc: Cy Dunn <cy@example.net>\nBcc: Hidden Person <hidden@example.net>\nDate: 2026-03-10T09:30:00 (UTC)";
    assert_eq!(header_of(readout)?, expected);
    Ok(())
}

#[test]
fn a_recipient_whose_smtp_property_holds_no_address_falls_back_to_the_address_property() -> Tested<()> {
    let ben = Recipient { name: "Ben Cole", smtp: "/O=EXAMPLE/CN=BEN", kind: Some(1) };
    let bytes = bare(&[]).recipient("", 0, &ben).wide(&recipient_at("", 0), ADDRESS, "ben@example.com").build()?;
    assert_eq!(values(&only(read_outlook(bytes)?)?.fields, "to"), ["ben@example.com"]);
    Ok(())
}

#[test]
fn a_recipient_with_a_properties_stream_without_a_kind_counts_as_to() -> Tested<()> {
    let ana = Recipient { name: "Ana Hart", smtp: "ana@example.org", kind: None };
    let bytes = bare(&[]).recipient("", 0, &ana).fixed(&recipient_at("", 0), PART_HEADER, &[]).build()?;
    assert_eq!(values(&only(read_outlook(bytes)?)?.fields, "to"), ["ana@example.org"]);
    Ok(())
}

#[test]
fn a_recipient_without_an_address_gives_its_name() -> Tested<()> {
    let desk = Recipient { name: "Dock Office", smtp: "", kind: Some(1) };
    let readout = only(read_outlook(bare(&[]).recipient("", 0, &desk).build()?)?)?;
    assert_eq!(values(&readout.fields, "to"), ["Dock Office"]);
    assert_eq!(header_of(readout)?, "To: Dock Office");
    Ok(())
}

#[test]
fn the_date_is_the_submit_time_and_without_it_the_delivery_time() -> Tested<()> {
    let first = only(read_outlook(bare(&[time(SUBMITTED, 0)]).build()?)?)?;
    assert_eq!(values(&first.fields, "date"), ["1970-01-01T00:00:00"]);
    let both = bare(&[time(DELIVERED, DELIVERED_AT), time(SUBMITTED, SENT)]).build()?;
    let delivery = bare(&[time(DELIVERED, DELIVERED_AT)]).build()?;
    let submit = only(read_outlook(both)?)?;
    let delivered = only(read_outlook(delivery)?)?;
    assert_eq!(values(&submit.fields, "date"), ["2026-03-10T09:30:00"]);
    assert_eq!(header_of(submit)?, "Date: 2026-03-10T09:30:00 (UTC)");
    assert_eq!(values(&delivered.fields, "date"), ["2026-03-09T18:05:00"]);
    assert_eq!(header_of(delivered)?, "Date: 2026-03-09T18:05:00 (UTC)");
    Ok(())
}

#[test]
fn a_missing_a_pre_1970_and_a_wrongly_typed_time_give_no_date() -> Tested<()> {
    let before = Fixed { id: SUBMITTED, kind: 0x0040, value: 100 };
    let wrong = number(SUBMITTED, 1_773_135_000);
    let short = Msg::new().put("", "__properties_version1.0", vec![0; 10]);
    let cases = [bare(&[]), bare(&[before]), bare(&[wrong]), short.wide("", SUBJECT, "Plain")];
    for case in cases {
        let readout = only(read_outlook(case.wide("", SENDER_NAME, "Mara Quill").build()?)?)?;
        assert_eq!(values(&readout.fields, "date"), Vec::<String>::new());
        assert_eq!(header_of(readout)?, "From: Mara Quill");
    }
    Ok(())
}

#[test]
fn the_last_year_of_four_digits_is_a_date_and_the_next_one_is_not() -> Tested<()> {
    let last = only(read_outlook(bare(&[time(SUBMITTED, 253_402_300_799)]).build()?)?)?;
    let next_bytes = bare(&[time(SUBMITTED, 253_402_300_800)]).wide("", SENDER_NAME, "Mara Quill").build()?;
    let next = only(read_outlook(next_bytes)?)?;
    assert_eq!(values(&last.fields, "date"), ["9999-12-31T23:59:59"]);
    assert_eq!(header_of(last)?, "Date: 9999-12-31T23:59:59 (UTC)");
    assert_eq!(values(&next.fields, "date"), Vec::<String>::new());
    assert_eq!(header_of(next)?, "From: Mara Quill");
    Ok(())
}

#[test]
fn a_sender_address_that_is_an_exchange_path_gives_the_name_only() -> Tested<()> {
    let bytes =
        bare(&[]).wide("", SENDER_NAME, "Mara Quill").wide("", SENDER_ADDRESS, "/O=EXAMPLE/OU=HQ/CN=MQUILL").build()?;
    let readout = only(read_outlook(bytes)?)?;
    assert_eq!(values(&readout.fields, "from"), ["Mara Quill"]);
    assert_eq!(header_of(readout)?, "From: Mara Quill");
    Ok(())
}

#[test]
fn the_smtp_sender_address_wins_over_the_plain_one_and_the_plain_one_serves_without_it() -> Tested<()> {
    let both = bare(&[]).wide("", SENDER_SMTP, "mara@example.org").wide("", SENDER_ADDRESS, "other@example.net");
    let plain = bare(&[]).wide("", SENDER_ADDRESS, "other@example.net");
    let froms: Vec<Vec<String>> = [both, plain]
        .into_iter()
        .map(|msg| -> Tested<Vec<String>> {
            let readouts = read_outlook(msg.wide("", SENDER_NAME, "Mara Quill").build()?)?;
            Ok(values(&only(readouts)?.fields, "from"))
        })
        .collect::<Tested<_>>()?;
    assert_eq!(froms, [vec!["mara@example.org".to_owned()], vec!["other@example.net".to_owned()]]);
    Ok(())
}

#[test]
fn a_message_without_a_sender_has_no_from_field_and_no_line() -> Tested<()> {
    let readout = only(read_outlook(bare(&[time(SUBMITTED, SENT)]).build()?)?)?;
    assert_eq!(
        readout,
        letter("", vec![field("date", "2026-03-10T09:30:00")], vec![paragraph("Date: 2026-03-10T09:30:00 (UTC)")])
    );
    Ok(())
}

#[test]
fn a_plain_body_beats_an_html_body() -> Tested<()> {
    let bytes = bare(&[]).wide("", BODY_TEXT, "Plain words.").binary("", BODY_HTML, b"<p>Html words.</p>").build()?;
    assert_eq!(pieces(only(read_outlook(bytes)?)?)?, vec![paragraph("Plain words.")]);
    Ok(())
}

#[test]
fn an_html_body_as_binary_is_read_through_the_html_reader() -> Tested<()> {
    let page = b"<style>p { color: red }</style><script>alert(1)</script><h2>Notice</h2><p>Lanterns burn.</p>";
    let readout = only(read_outlook(bare(&[]).binary("", BODY_HTML, page).build()?)?)?;
    assert_eq!(pieces(readout)?, vec![piece(Kind::Heading(2), "Notice"), paragraph("Lanterns burn.")]);
    Ok(())
}

#[test]
fn an_html_body_as_text_is_read_through_the_html_reader() -> Tested<()> {
    let bytes = bare(&[]).wide("", BODY_HTML, "<h2>Notice</h2><p>Lanterns burn.</p>").build()?;
    assert_eq!(
        pieces(only(read_outlook(bytes)?)?)?,
        vec![piece(Kind::Heading(2), "Notice"), paragraph("Lanterns burn.")]
    );
    Ok(())
}

#[test]
fn an_empty_plain_body_leaves_room_for_the_html_body() -> Tested<()> {
    let bytes = bare(&[]).wide("", BODY_TEXT, "").binary("", BODY_HTML, b"<p>Html words.</p>").build()?;
    assert_eq!(pieces(only(read_outlook(bytes)?)?)?, vec![paragraph("Html words.")]);
    Ok(())
}

#[test]
fn a_message_without_any_body_gives_only_its_head() -> Tested<()> {
    let bytes =
        bare(&[time(SUBMITTED, SENT)]).wide("", SUBJECT, "Harbor plan").wide("", SENDER_NAME, "Mara Quill").build()?;
    let expected = letter(
        "",
        vec![field("subject", "Harbor plan"), field("date", "2026-03-10T09:30:00"), field("from", "Mara Quill")],
        vec![piece(Kind::Heading(1), "Harbor plan"), paragraph("From: Mara Quill\nDate: 2026-03-10T09:30:00 (UTC)")],
    );
    assert_eq!(only(read_outlook(bytes)?)?, expected);
    Ok(())
}

#[test]
fn a_recipient_of_a_message_sent_again_keeps_its_kind() -> Tested<()> {
    let again = |name: &'static str, kind| Recipient { name, smtp: "", kind: Some(kind | 0x9000_0000) };
    let bytes = bare(&[])
        .recipient("", 0, &again("Ana", TO))
        .recipient("", 1, &again("Ben", CC))
        .recipient("", 2, &again("Cy", BCC))
        .build()?;
    let readout = only(read_outlook(bytes)?)?;
    let told = ["to", "cc", "bcc"].map(|name| values(&readout.fields, name));
    assert_eq!(told, [vec!["Ana"], vec!["Ben"], vec!["Cy"]]);
    Ok(())
}
