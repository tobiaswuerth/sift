use crate::mail_build::read_outlook;
use crate::mail_msg::bare;
use crate::msg_build::{
    ADDRESS_SMTP, Attachment, BODY_HTML, Msg, SHOWN_NAME, SUBJECT, TOP_HEADER, recipient_at, standard_msg,
};
use crate::office::Tested;

const NO_MESSAGE: &str = "is not an Outlook message that can be read";
const BIG: usize = 6000;
const CUT: usize = 8 * 512;

fn cut(label: &str, msg: Msg) -> Tested<String> {
    let bytes = msg.build()?;
    let kept = bytes.get(..bytes.len().saturating_sub(CUT)).ok_or("a prefix")?.to_vec();
    Ok(read_outlook(kept).err().ok_or_else(|| format!("{label} gave no refusal"))?.to_string())
}

#[test]
fn a_stream_whose_sectors_are_cut_off_refuses_the_message() -> Tested<()> {
    let data = vec![b'a'; BIG];
    let text = "a".repeat(BIG / 2);
    let recipient = recipient_at("", 0);
    let attached = Attachment { long: Some("big.txt"), data: Some(&data), ..Attachment::default() };
    let named = Attachment { long: Some(&text), ..Attachment::default() };
    let cases = [
        ("attachment data", standard_msg("", TOP_HEADER).attachment("", 0, &attached)),
        ("attachment name", standard_msg("", TOP_HEADER).attachment("", 0, &named)),
        ("html as binary", bare(&[]).binary("", BODY_HTML, &data)),
        ("html as text", bare(&[]).wide("", BODY_HTML, &text)),
        ("narrow subject", bare(&[]).narrow("", SUBJECT, &data)),
        (
            "recipient name",
            bare(&[]).wide(&recipient, ADDRESS_SMTP, "a@example.org").wide(&recipient, SHOWN_NAME, &text),
        ),
        ("recipient properties", bare(&[]).fixed(&recipient, BIG, &[])),
        ("message properties", Msg::new().fixed("", BIG, &[])),
    ];
    for (label, msg) in cases {
        assert_eq!(cut(label, msg)?.split(": ").next(), Some(NO_MESSAGE), "{label}");
    }
    Ok(())
}
