use sift_engine::call::Call;
use sift_engine::reply::Reply;

use crate::far::through;
use crate::replies::assert_round;
use crate::rig::Tested;

fn answered(body: &str) -> Result<Reply, Box<dyn std::error::Error>> {
    Ok(through("/v1/stop", 200, body, &Call::Stop)??)
}

#[test]
fn what_a_stop_cut_off_survives_the_trip() -> Tested {
    let note = "a sync of `notes` was still running: `sift sync` finishes it";
    assert_round(&Call::Stop, &Reply::Stopping { note: Some(note.to_owned()) })
}

#[test]
fn an_answer_without_a_note_or_that_cannot_be_read_is_a_stop_with_nothing_cut_off() -> Tested {
    for body in [r#"{"stopping":true}"#, "{}", "", "gone", r#"{"stopping":true,"note":7}"#, r#"{"note":null}"#] {
        assert_eq!(answered(body)?, Reply::Stopping { note: None }, "{body}");
    }
    Ok(())
}

#[test]
fn a_note_longer_than_a_thousand_letters_is_cut() -> Tested {
    let noted = |letters: usize| answered(&format!(r#"{{"stopping":true,"note":"{}"}}"#, "ß".repeat(letters)));
    assert_eq!(noted(1_000)?, Reply::Stopping { note: Some("ß".repeat(1_000)) });
    assert_eq!(noted(1_001)?, Reply::Stopping { note: Some(format!("{}…", "ß".repeat(1_000))) });
    Ok(())
}
