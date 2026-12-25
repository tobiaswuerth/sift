use std::path::Path;

use sift_model::formula::Purpose;
use sift_model::gpu::Misfit;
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

const fn near(needs: u64, tenths_of_gibibytes: u64) -> bool {
    let measured = tenths_of_gibibytes.saturating_mul(1 << 30).div_euclid(10).saturating_add(1 << 29);
    needs.abs_diff(measured) <= 70_000_000
}

#[test]
fn what_an_engine_needs_is_what_was_measured_of_it_and_half_a_gigabyte_for_its_worker() {
    let needs = |kind: Purpose, rows: u32, tokens: u32| Rung { rows, tokens }.needs(kind);
    for (rows, measured) in [(4, 11), (8, 15), (16, 24), (32, 42), (64, 77)] {
        let needed = needs(Purpose::Embedding, rows, 4_096);
        assert!(near(needed, measured), "{rows} rows need {needed}");
    }
    for (rows, measured) in [(20, 7), (100, 12)] {
        let needed = needs(Purpose::Ranking, rows, 512);
        assert!(near(needed, measured), "{rows} pairs need {needed}");
    }
    assert_eq!(needs(Purpose::Embedding, u32::MAX, u32::MAX), u64::MAX);
}

#[test]
fn an_engine_fits_what_is_free_only_with_a_gigabyte_left_beside_it() {
    let rung = Rung { rows: 32, tokens: 4_096 };
    let least = rung.needs(Purpose::Embedding).saturating_add(1 << 30);
    assert_eq!(rung.fits(Purpose::Embedding, least), Ok(()));
    let short = least.saturating_sub(1);
    let refused = rung.fits(Purpose::Embedding, short).err();
    let needs = rung.needs(Purpose::Embedding);
    assert_eq!(refused, Some(Misfit::Room { free: short, needs, beside: 1 << 30 }));
    let said = refused.map(|misfit| misfit.to_string());
    let wanted = "it needs 5.1 GB of the GPU's memory with 1.1 GB left free beside it, and 6.1 GB are free";
    assert_eq!(said.as_deref(), Some(wanted));
    assert_eq!(rung.fits(Purpose::Embedding, 0), Err(Misfit::Room { free: 0, needs, beside: 1 << 30 }));
}

#[test]
fn the_usual_size_has_the_first_turn_then_the_smaller_ones_and_a_larger_one_only_after_them() {
    let ordered = |kind: Purpose, mut rows: Vec<u32>| {
        rows.sort_by_key(|rows| Rung { rows: *rows, tokens: 512 }.turn(kind));
        rows
    };
    assert_eq!(ordered(Purpose::Embedding, vec![64, 4, 33, 32, 8, 16]), [32, 16, 8, 4, 33, 64]);
    assert_eq!(ordered(Purpose::Ranking, vec![100, 4, 20]), [20, 4, 100]);
}
