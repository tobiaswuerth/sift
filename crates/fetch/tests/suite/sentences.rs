use std::path::PathBuf;
use std::time::Duration;

use sift_fetch::transport::{Hurdle, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;

const BY_HAND: &str = "or copy the folder from the sift home of a machine that has it to the same place here";

struct Told {
    refusal: Unfetched,
    sentence: String,
}

fn told(refusal: Unfetched, sentence: impl Into<String>) -> Told {
    Told { refusal, sentence: sentence.into() }
}

fn file() -> String {
    "weights".to_owned()
}

fn stopped() -> Vec<Told> {
    let host = "models.example.org".to_owned();
    vec![
        told(
            Unfetched::Unreached(Unreached {
                hurdle: Hurdle::Network,
                host: host.clone(),
                cause: "no route".to_owned(),
            }),
            format!(
                "models.example.org could not be reached (no route): connect this machine to the network, {BY_HAND}"
            ),
        ),
        told(
            Unfetched::Unreached(Unreached {
                hurdle: Hurdle::Answer,
                host: host.clone(),
                cause: "it hung up".to_owned(),
            }),
            format!(
                "models.example.org was reached, but gave no answer that can be read (it hung up): try again later, \
                 {BY_HAND}"
            ),
        ),
        told(
            Unfetched::Unreached(Unreached { hurdle: Hurdle::Greeting, host, cause: "it has no TLS 1.3".to_owned() }),
            format!(
                "models.example.org was reached, but no secure connection to it was made (it has no TLS 1.3): check \
                 the clock of this machine and any proxy it goes through, {BY_HAND}"
            ),
        ),
    ]
}

fn served() -> Vec<Told> {
    vec![
        told(
            Unfetched::Refused { file: file(), status: 503 },
            format!("the server answered 503 for `weights`: try again later, {BY_HAND}"),
        ),
        told(
            Unfetched::Astray { file: file(), to: "http://example.org".to_owned() },
            format!(
                "`weights` was sent on to `http://example.org`, which is no HTTPS address or one move too many: \
                 try again later, {BY_HAND}"
            ),
        ),
        told(
            Unfetched::Marred { file: file(), how: Marred::Mismatched },
            format!(
                "`weights` did not arrive as it was published, and nothing was put in place: try again, \
                 {BY_HAND}"
            ),
        ),
        told(
            Unfetched::Marred { file: file(), how: Marred::Overlong { length: 12 } },
            format!("the server sent more than the 12 bytes of `weights` and was cut off: try again, {BY_HAND}"),
        ),
        told(
            Unfetched::Marred { file: file(), how: Marred::Cut { held: 3, length: 12, cause: "reset".to_owned() } },
            "the connection ended after 3 of 12 bytes of `weights` (reset): run the command again to go on from \
             there",
        ),
        told(
            Unfetched::Marred { file: file(), how: Marred::Stalled { patience: Duration::from_secs(30) } },
            "the server sent nothing of `weights` for 30 s: run the command again to go on from where it stopped",
        ),
    ]
}

fn unparted() -> Told {
    let refusal = Unfetched::Marred { file: file(), how: Marred::Unparted };
    let said = "the server sends no part of an archive alone, and nothing of `weights` was taken: try again later";
    told(refusal, format!("{said}, {BY_HAND}"))
}

fn local() -> Vec<Told> {
    let folder = PathBuf::from("store");
    vec![
        told(Unfetched::from(Unfit::Name("x".to_owned())), Unfit::Name("x".to_owned()).to_string()),
        told(Unfetched::from(Failure::Missing(folder.clone())), "store is missing"),
        told(
            Unfetched::Cramped { folder, needed: 100, free: 7 },
            "the download needs 100 bytes more and store has 7 free: make room, then run the command again",
        ),
        told(
            Unfetched::Busy { label: "tiny".to_owned() },
            "another sift is fetching `tiny` right now: wait for it, then run the command again",
        ),
        told(
            Unfetched::Marred {
                file: "tiny".to_owned(),
                how: Marred::Broken { cause: "the work broke off".to_owned() },
            },
            "the fetch of `tiny` broke off (the work broke off): run the command again to go on from there",
        ),
        told(
            Unfetched::Rootless("no roots here".to_owned()),
            format!("no roots here: give this machine trusted certificates, {BY_HAND}"),
        ),
    ]
}

#[test]
fn every_refusal_is_one_plain_sentence() {
    let cases: Vec<Told> = stopped().into_iter().chain(served()).chain([unparted()]).chain(local()).collect();
    let shown: Vec<String> = cases.iter().map(|case| case.refusal.to_string()).collect();
    let expected: Vec<String> = cases.iter().map(|case| case.sentence.clone()).collect();
    assert_eq!(shown, expected);
}

#[test]
fn text_of_a_peer_is_told_without_unseen_letters_and_cut_after_256() {
    let to = "\u{1b}a\u{202e}b\u{200b}\u{200f}\u{2028}\u{2060}\u{2066}\u{2069}\u{feff}\u{7f}\u{fc}".to_owned();
    let dirty = Unfetched::Astray { file: file(), to }.to_string();
    assert_eq!(dirty.split('`').nth(3), Some("ab\u{fc}"));
    let shown = |count: usize| {
        let said = Unfetched::Astray { file: file(), to: "a".repeat(count) }.to_string();
        said.split('`').nth(3).map(str::to_owned)
    };
    assert_eq!([shown(256), shown(257)], [Some("a".repeat(256)), Some(format!("{}...", "a".repeat(256)))]);
    let cause = "c".repeat(300);
    let cut = Unfetched::Marred { file: file(), how: Marred::Cut { held: 3, length: 12, cause } }.to_string();
    assert_eq!(cut.matches(&format!("({}...)", "c".repeat(256))).count(), 1, "{cut}");
}
