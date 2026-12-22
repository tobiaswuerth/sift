use sift_engine::fault::Fault;
use sift_engine::secret::{fresh, fresh_from};

use crate::rig::Tested;

#[test]
fn a_secret_comes_from_the_bytes_it_is_given_and_a_source_that_cannot_give_them_is_told() {
    let made = fresh_from(|bytes: &mut [u8]| {
        bytes.fill(0xab);
        Ok::<(), String>(())
    });
    assert_eq!(made, Ok("ab".repeat(24)));
    let refused = fresh_from(|_: &mut [u8]| Err("the system has no randomness".to_owned()));
    assert_eq!(refused, Err(Fault::Failed("no random token could be made: the system has no randomness".to_owned())));
}

#[test]
fn a_fresh_secret_is_forty_eight_hex_digits_and_never_the_same_twice() -> Tested {
    let (first, second) = (fresh()?, fresh()?);
    assert_eq!(first.len(), 48);
    assert_eq!(first.bytes().filter(|byte| !byte.is_ascii_hexdigit()).count(), 0, "{first}");
    assert_ne!(first, second);
    Ok(())
}
