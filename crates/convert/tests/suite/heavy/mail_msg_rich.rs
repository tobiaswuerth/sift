use crate::mail_msg_rich::MOST_RAW;
use crate::mail_msg_rich::body_of;
use crate::mail_msg_rich::rich;
use crate::mail_msg_rich::said;
use crate::msg_build::stored;
use crate::office::Tested;

#[test]
fn a_stored_body_of_exactly_64_mib_is_read() -> Tested<()> {
    let mut text = b"{\\rtf1 a}".to_vec();
    text.resize(usize::try_from(MOST_RAW)?, 0);
    assert_eq!(body_of(rich(&stored(&text)?))?, said("a"));
    Ok(())
}
