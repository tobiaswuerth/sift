use sift_engine::access::Rights;
use sift_engine::reply::Reply;
use sift_engine::tokens;
use sift_serve::wire::printed::{Notice, shown, token_added, token_list, token_withdrawn};

use crate::rig::{Given, Rig, Tested, minted};

#[test]
fn a_token_given_out_is_printed_with_its_text_and_a_listing_and_a_withdrawal_without_it() -> Tested {
    let rig = Rig::seeded()?;
    let wide = Given { name: "wide", collections: &["beta", "alpha"], rights: Rights { sync: true }, secret: "s3" };
    let given = token_added("wide", &minted(&rig.home, &wide)?);
    assert_eq!(
        given,
        concat!(
            "{\n  \"name\": \"wide\",\n  \"token\": \"s3\",\n  \"collections\": [\n    \"alpha\",\n    \"beta\"\n  ],\n",
            "  \"rights\": [\n    \"search\",\n    \"read\",\n    \"sync\"\n  ]\n}"
        )
    );
    let listed = token_list(&tokens::listed(&rig.home)?);
    assert_eq!(
        listed,
        concat!(
            "{\n  \"tokens\": [\n    {\n      \"name\": \"wide\",\n      \"collections\": [\n        \"alpha\",\n",
            "        \"beta\"\n      ],\n      \"rights\": [\n        \"search\",\n        \"read\",\n        \"sync\"\n",
            "      ]\n    }\n  ]\n}"
        )
    );
    assert_eq!(token_withdrawn("wide"), "{\n  \"withdrawn\": \"wide\"\n}");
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
    assert_eq!(shown(&Reply::Stopping { note: None }), "{\n  \"stopping\": true\n}");
    let noted = Reply::Stopping { note: Some("a sync was cut off".to_owned()) };
    assert_eq!(shown(&noted), "{\n  \"stopping\": true,\n  \"note\": \"a sync was cut off\"\n}");
}
