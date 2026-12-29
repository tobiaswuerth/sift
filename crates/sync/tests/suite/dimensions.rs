use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::Asker;
use sift_encode::{Encoder, TextRole, Urgency, vectors};
use sift_index::vectors::code;
use sift_sync::Plan;
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::Kit;

use crate::support::{plan, put, run, tag};

const EVERY: Duration = Duration::from_millis(20);
const DOCUMENTS: usize = 20;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asking(encoder: &Arc<dyn Encoder>, dimensions: Option<u32>) -> Plan {
    Plan { encoder: Some(at_hand(Arc::clone(encoder))), dimensions, ..plan(100, EVERY) }
}

struct Held {
    widths: BTreeSet<u32>,
    codes: BTreeSet<Vec<u8>>,
}

fn held(kit: &Kit) -> Result<Held, Box<dyn std::error::Error>> {
    let snapshot = kit.collection.snapshot();
    let (mut widths, mut codes) = (BTreeSet::new(), BTreeSet::new());
    for file in snapshot.parts().iter().flat_map(|part| part.vectors.iter()) {
        widths.insert(file.width());
        let stored = file.codes(kit.collection.bulk(), 0..file.rows())?;
        codes.extend(stored.chunks(usize::try_from(file.width())?).map(<[u8]>::to_vec));
    }
    Ok(Held { widths, codes })
}

fn cut(encoder: &Arc<dyn Encoder>, kept: usize) -> Result<BTreeSet<Vec<u8>>, Box<dyn std::error::Error>> {
    let mut expected = BTreeSet::new();
    for number in 0..DOCUMENTS {
        let ids = encoder.tokens(&format!("ferry {} cargo", tag(number)), TextRole::Passage)?;
        let whole = vectors(encoder.as_ref(), vec![ids], Urgency::Bulk, &Asker::default())?.pop().ok_or("a vector")?;
        let prefix = whole.get(..kept).ok_or("a prefix")?;
        expected.insert(code(prefix).into_iter().map(i8::cast_unsigned).collect());
    }
    Ok(expected)
}

#[test]
fn a_collection_that_keeps_64_dimensions_stores_the_first_64_of_each_vector() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    let report = run(&kit, asking(&encoder, Some(64)))?;
    assert_eq!((report.encoded, report.meaning), (20, None));
    let stored = held(&kit)?;
    assert_eq!((stored.widths, stored.codes), (BTreeSet::from([64]), cut(&encoder, 64)?));
    Ok(())
}

#[test]
fn a_collection_without_the_setting_stores_every_dimension_the_model_gives() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    let report = run(&kit, asking(&encoder, None))?;
    assert_eq!((report.encoded, report.meaning), (20, None));
    let stored = held(&kit)?;
    assert_eq!((stored.widths, stored.codes), (BTreeSet::from([128]), cut(&encoder, 128)?));
    Ok(())
}

#[test]
fn more_dimensions_than_the_model_gives_or_none_at_all_are_refused_with_the_models_number() -> Tested {
    for asked in [129, 0] {
        let kit = Kit::new()?;
        put(&kit, 0, DOCUMENTS);
        let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
        let report = run(&kit, asking(&encoder, Some(asked)))?;
        let said = format!(
            "store: the collection is set to keep {asked} dimensions of each vector, and the model gives \
             128: set between 1 and 128"
        );
        assert_eq!((report.encoded, report.meaning), (0, Some(said)), "{asked}");
        assert_eq!(held(&kit)?.widths.len(), 0);
    }
    Ok(())
}

#[test]
fn a_store_whose_vectors_keep_another_number_of_dimensions_is_refused_with_what_to_do() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    run(&kit, asking(&encoder, None))?;
    put(&kit, DOCUMENTS, 5);
    let report = run(&kit, asking(&encoder, Some(64)))?;
    let said = "store: its vectors keep 128 dimensions and 64 are asked: remove the collection and add it \
                anew with the dimensions it shall keep";
    assert_eq!((report.encoded, report.meaning.as_deref()), (0, Some(said)));
    assert_eq!(held(&kit)?.widths, BTreeSet::from([128]));
    Ok(())
}
