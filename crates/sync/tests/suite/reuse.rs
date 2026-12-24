use std::sync::Arc;

use sift_encode::Encoder;
use sift_testkit::encoder::Fake;

use crate::rig::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_row_just_past_the_end_of_a_vector_is_not_reused() -> Tested {
    let rig = Rig::new()?;
    let shared = "ferry granite".to_owned();
    let donor = rig.craft(&["ferry alpha".to_owned(), shared.clone()])?;
    rig.attach_span(donor, 0, 1, 128)?;
    rig.craft(&[shared])?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let report = rig.encoded(&encoder)?;
    assert_eq!((report.encoded, report.meaning), (2, None));
    Ok(())
}
