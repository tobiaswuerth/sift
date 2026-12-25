use std::path::Path;

use sift_model::trial::{EngineTrial, TRIAL_RECORD};
use sift_model::unfit::Unfit;
use sift_testkit::memory::refuse_a_read;

use crate::parts::{Rig, Tested};

const TRIAL: EngineTrial = EngineTrial { mebibytes: 4_301, tokens_a_second: 493_000 };

fn said(read: Result<EngineTrial, Unfit>) -> String {
    read.err().map_or_else(String::new, |unfit| unfit.to_string())
}

#[test]
fn a_trial_is_written_and_read_back_as_it_was_and_needs_what_it_held() -> Tested {
    assert_eq!(TRIAL.written(), r#"{"mebibytes":4301,"tokens_a_second":493000}"#);
    assert_eq!(EngineTrial::read(TRIAL.written().as_bytes())?, TRIAL);
    assert_eq!(TRIAL.needs(), 4_301 << 20);
    assert_eq!(EngineTrial::measured((4_300 << 20) + 1, 493_000), TRIAL);
    assert_eq!(EngineTrial::measured(0, 0), EngineTrial { mebibytes: 1, tokens_a_second: 1 });
    Ok(())
}

#[test]
fn a_trial_with_a_number_out_of_bounds_or_a_strange_key_is_refused_with_the_way_out() {
    let odd = [
        (r#"{"mebibytes":0,"tokens_a_second":1}"#, "has a `mebibytes` of 0, which must lie between 1 and 1048576"),
        (
            r#"{"mebibytes":1048577,"tokens_a_second":1}"#,
            "has a `mebibytes` of 1048577, which must lie between 1 and 1048576",
        ),
        (r#"{"mebibytes":1}"#, "lacks `tokens_a_second`"),
        (
            r#"{"mebibytes":1,"tokens_a_second":1,"a":2}"#,
            "has the key `a` in what it was measured at, which sift does not know",
        ),
    ];
    for (record, what) in odd {
        let wanted = format!(
            "the record beside this engine cannot be used, as it {what}: build the engine again with `sift-model engine`"
        );
        assert_eq!(said(EngineTrial::read(record.as_bytes())), wanted);
    }
}

#[test]
fn the_trial_is_read_from_beside_the_context_and_an_engine_without_one_has_none() -> Tested {
    let rig = Rig::new();
    let context = Path::new("engines/a-gpu/16x512/context.onnx");
    assert_eq!(EngineTrial::beside(&rig.memory, context, rig.deadline())?, None);
    rig.put(&context.with_file_name(TRIAL_RECORD), TRIAL.written().as_bytes())?;
    assert_eq!(EngineTrial::beside(&rig.memory, context, rig.deadline())?, Some(TRIAL));
    refuse_a_read(&rig.memory.faults, TRIAL_RECORD);
    assert!(matches!(EngineTrial::beside(&rig.memory, context, rig.deadline()), Err(Unfit::Unreadable(_))));
    Ok(())
}
