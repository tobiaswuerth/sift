use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_serve::token::{token, token_from};
use sift_serve::wire::printed::{Notice, shown};

use crate::rig::Tested;

#[test]
fn a_token_comes_from_the_bytes_it_is_given_and_a_source_that_cannot_give_them_is_told() {
    let made = token_from(|bytes: &mut [u8]| {
        bytes.fill(0xab);
        Ok::<(), String>(())
    });
    assert_eq!(made, Ok("ab".repeat(24)));
    let refused = token_from(|_: &mut [u8]| Err("the system has no randomness".to_owned()));
    assert_eq!(refused, Err(Fault::Failed("no random token could be made: the system has no randomness".to_owned())));
}

#[test]
fn a_drawn_token_is_forty_eight_hex_digits_and_never_the_same_twice() -> Tested {
    let (first, second) = (token()?, token()?);
    assert_eq!(first.len(), 48);
    assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()), "{first}");
    assert_ne!(first, second);
    Ok(())
}

#[test]
fn a_notice_prints_its_pairs_in_order_with_null_for_a_missing_value() {
    let printed = Notice::new().with("name", Some("a \"b\"\n")).with("none", None).shown();
    assert_eq!(printed, "{\n  \"name\": \"a \\\"b\\\"\\n\",\n  \"none\": null\n}");
    assert_eq!(Notice::new().shown(), "{}");
}

#[test]
fn a_reply_is_shown_over_several_lines() {
    assert_eq!(shown(&Reply::Stopping), "{\n  \"stopping\": true\n}");
}
