use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::{Call, Searched, Wait};
use sift_engine::engine::Engine;
use sift_engine::reply::ModelStatus;
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, answered, searched, status, sync};

const NOTES: [(&str, &str); 2] = [("a.md", "amber cedar delta ember"), ("b.md", "fjord garnet harbor island")];
const TEN_MINUTES: Duration = Duration::from_mins(10);
const A_MINUTE: Duration = Duration::from_mins(1);
const UNMEANT: &str = "meaning was left out, as the model did not answer: the words were searched; search again, and look at `sift status` if this stays";
const UNMEANT_IN_TIME: &str = "meaning was left out, as the time ran out before the model answered";
const ENDED: &str = "the model worker did not answer within 11 min: it is ended";

fn hurried(engine: &Engine) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let asked = Searched { deadline: Some(Duration::from_millis(50)), ..searched(&["amber"], &[], 5) };
    Ok(answered(engine, &Call::Search(asked))?.partial)
}

#[test]
fn a_model_that_hangs_while_only_searches_wait_is_ended_after_eleven_minutes_and_started_anew() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let hanging = Fake::with("m", Manner { pausing_at: Some(1), ..Manner::default() });
    let served = Serving::with(rig.model()?, "tok", hanging)?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(rig.engine()?);
    sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(hurried(&engine)?.as_deref(), Some(UNMEANT_IN_TIME));
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    rig.clock.advance(TEN_MINUTES);
    assert_eq!(hurried(&engine)?.as_deref(), Some(UNMEANT_IN_TIME));
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    rig.clock.advance(A_MINUTE);
    assert_eq!(hurried(&engine)?.as_deref(), Some(UNMEANT));
    let gone = format!("{ENDED}; the model has ended and is started anew by the next call that needs it");
    assert_eq!(status(&engine)?.model, ModelStatus::Failed(gone));
    served.resume();
    until(|| hurried(&engine).is_ok_and(|partial| partial.is_none()));
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    Ok(())
}
