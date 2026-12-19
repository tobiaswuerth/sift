use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_sync::meaning::encoded;
use sift_testkit::encoder::Fake;

use crate::rig::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(20);

#[test]
fn a_vector_of_another_width_is_not_reused_for_a_row_inside_its_range() -> Tested {
    let rig = Rig::new()?;
    let shared = "ferry granite".to_owned();
    let donor = rig.craft(&["ferry alpha".to_owned(), shared.clone()])?;
    rig.attach(donor, 0, 1)?;
    let fresh = rig.craft(&[shared])?;
    rig.attach(fresh, 0, 1)?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let meaning = encoded(&rig.pool, &rig.collection, &encoder, EVERY, &|_| {})?;
    assert_eq!((meaning.encoded, meaning.failed), (1, None));
    Ok(())
}

#[test]
fn a_row_just_past_the_end_of_a_vector_is_not_reused() -> Tested {
    let rig = Rig::new()?;
    let shared = "ferry granite".to_owned();
    let donor = rig.craft(&["ferry alpha".to_owned(), shared.clone()])?;
    rig.attach_span(donor, 0, 1, 128)?;
    rig.craft(&[shared])?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let meaning = encoded(&rig.pool, &rig.collection, &encoder, EVERY, &|_| {})?;
    assert_eq!((meaning.encoded, meaning.failed), (2, None));
    Ok(())
}
