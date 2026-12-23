use std::sync::Arc;

use sift_encode::{Encoder, Encoding, Urgency, WorkerFault, encoding, vectors};
use sift_testkit::encoder::{Fake, Manner};

use crate::Tested;

const UNWHOLE: &str = "the model answered with vectors that are missing, of another width, not numbers or not of length \
                       one: check the model folder, then sync again";

struct Asked {
    fake: Arc<Fake>,
    rows: Vec<Vec<u32>>,
}

fn asked(manner: Manner, texts: &[&str]) -> Result<Asked, WorkerFault> {
    let fake = Arc::new(Fake::with("m", manner));
    let rows = texts.iter().map(|text| fake.tokens(text, false)).collect::<Result<_, _>>()?;
    Ok(Asked { fake, rows })
}

impl Asked {
    fn encoding(&self) -> Result<Encoding, WorkerFault> {
        encoding(self.fake.as_ref(), self.rows.clone(), Urgency::Bulk)
    }
}

fn numberless() -> Manner {
    Manner { numberless: Some("void".to_owned()), ..Manner::default() }
}

#[test]
fn a_row_that_is_no_number_costs_its_own_vector_and_none_beside_it() -> Tested {
    let mixed = asked(numberless(), &["amber cedar", "void", "fjord"])?;
    let judged = mixed.encoding()?.judged()?;
    assert_eq!(judged.iter().map(Option::is_some).collect::<Vec<_>>(), [true, false, true]);
    let alone = asked(numberless(), &["amber cedar"])?.encoding()?.finish()?;
    assert_eq!(judged.first().cloned().flatten(), alone.into_iter().next());
    let refused = vectors(mixed.fake.as_ref(), mixed.rows.clone(), Urgency::Bulk);
    assert_eq!(refused, Err(WorkerFault::Refused(UNWHOLE.to_owned())));
    Ok(())
}

#[test]
fn an_answer_that_lacks_a_row_is_refused_whole() -> Tested {
    let void = asked(numberless(), &["void", "void amber"])?;
    assert_eq!(void.encoding()?.judged(), Ok(vec![None, None]));
    let short = asked(Manner { mute: true, ..Manner::default() }, &["amber"])?;
    assert_eq!(short.encoding()?.judged(), Err(WorkerFault::Refused(UNWHOLE.to_owned())));
    assert_eq!(asked(numberless(), &[])?.encoding()?.judged(), Ok(Vec::new()));
    Ok(())
}
