use std::path::Path;

use sift_model::formula::Purpose;
use sift_model::rung::{ENGINE_RECORD, Rung, rungs, usual};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::memory::refuse_a_read;

use crate::parts::{Rig, Tested};

const ADVICE: &str = ": build the engine again with `sift-model engine`";

fn said(read: Result<Rung, Unfit>) -> String {
    read.err().map_or_else(String::new, |unfit| unfit.to_string())
}

#[test]
fn a_rung_is_written_and_read_back_as_it_was() -> Tested {
    let rung = Rung { rows: 16, tokens: 4_096 };
    assert_eq!(rung.written(), r#"{"rows":16,"tokens":4096}"#);
    assert_eq!(rung.folder(), "16x4096");
    assert_eq!(Rung::read(rung.written().as_bytes())?, rung);
    assert_eq!(Rung::read(br#"{"tokens":65536,"rows":1024}"#)?, Rung { rows: 1_024, tokens: 65_536 });
    Ok(())
}

#[test]
fn each_kind_of_model_has_its_rungs_and_the_one_an_engine_is_built_at_unasked() {
    assert_eq!(rungs(Purpose::Embedding), [4, 8, 16, 32]);
    assert_eq!(rungs(Purpose::Ranking), [20, 100]);
    assert_eq!([usual(Purpose::Embedding), usual(Purpose::Ranking)], [32, 20]);
}

#[test]
fn a_record_that_is_no_rung_is_refused_with_what_is_wrong() {
    let cases = [
        ("", "is not JSON (EOF while parsing a value at line 1 column 0)"),
        ("[]", "holds its size as something other than a JSON object"),
        (r#"{"rows":16}"#, "lacks `tokens`"),
        (r#"{"tokens":16}"#, "lacks `rows`"),
        (r#"{"rows":0,"tokens":64}"#, "has a `rows` of 0, which must lie between 1 and 1024"),
        (r#"{"rows":1025,"tokens":64}"#, "has a `rows` of 1025, which must lie between 1 and 1024"),
        (r#"{"rows":16,"tokens":65537}"#, "has a `tokens` of 65537, which must lie between 1 and 65536"),
        (r#"{"rows":16,"tokens":4294967296}"#, "has a `tokens` of 4294967296, which must lie between 1 and 65536"),
        (r#"{"rows":16,"tokens":64,"speed":1}"#, "has the key `speed` in its size, which sift does not know"),
        (r#"{"rows":"16","tokens":64}"#, "has a `rows` that is not a whole number"),
    ];
    for (text, what) in cases {
        let wanted = format!("the record beside this engine cannot be used, as it {what}{ADVICE}");
        assert_eq!(said(Rung::read(text.as_bytes())), wanted, "{text}");
    }
}

#[test]
fn the_record_is_read_from_beside_the_context_and_a_missing_or_overlong_one_is_refused() -> Tested {
    let rig = Rig::new();
    let context = Path::new("engines/a-gpu/context.onnx");
    let record = Path::new("engines/a-gpu").join(ENGINE_RECORD);
    let missing = format!("the record beside this engine cannot be used, as it is missing{ADVICE}");
    assert_eq!(said(Rung::beside(&rig.memory, context, rig.deadline())), missing);
    rig.put(&record, br#"{"rows":8,"tokens":512}"#)?;
    assert_eq!(Rung::beside(&rig.memory, context, rig.deadline())?, Rung { rows: 8, tokens: 512 });
    let padded = |spaces: usize| format!(r#"{{"rows":8,"tokens":512}}{}"#, " ".repeat(spaces));
    rig.put(&record, padded(1_002).as_bytes())?;
    assert_eq!(rig.memory.length(&record)?, 1_025);
    let large = format!("the record beside this engine cannot be used, as it is larger than 1024 bytes{ADVICE}");
    assert_eq!(said(Rung::beside(&rig.memory, context, rig.deadline())), large);
    rig.put(&record, padded(1_001).as_bytes())?;
    assert_eq!(Rung::beside(&rig.memory, context, rig.deadline())?, Rung { rows: 8, tokens: 512 });
    refuse_a_read(&rig.memory.faults, ENGINE_RECORD);
    let unreadable = Rung::beside(&rig.memory, context, rig.deadline());
    assert!(matches!(unreadable, Err(Unfit::Unreadable(_))), "{unreadable:?}");
    Ok(())
}
