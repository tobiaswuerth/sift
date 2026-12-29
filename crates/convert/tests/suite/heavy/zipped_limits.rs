use crate::office::Tested;
use crate::zipped::archive;
use crate::zipped::refusal;
use crate::zipped_limits::MOST_INSIDE;

#[test]
fn more_than_128_mib_of_text_in_all_refuses_the_whole_file() -> Tested<()> {
    let big = vec![b' '; MOST_INSIDE];
    let bytes = archive(&[("one.txt", &big), ("two.txt", &big)])?;
    assert_eq!(refusal(bytes)?, "holds more text than is read at once: unpack it");
    Ok(())
}
