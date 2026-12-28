use std::path::{Path, PathBuf};

use sift_infer::session::{Breakdown, EngineRefusal};
use sift_model::gpu::Misfit;

const RUNGS: &str = "rungs";

const fn roomless(needs: u64) -> Breakdown {
    Breakdown::Roomless(Misfit::Room { free: 1 << 30, needs, beside: 1 << 29 })
}

fn refusal(name: &str, failure: Breakdown) -> EngineRefusal {
    EngineRefusal { path: Path::new(RUNGS).join(name), failure }
}

fn said(refused: Vec<EngineRefusal>) -> String {
    Breakdown::Engines { folder: PathBuf::from(RUNGS), refused }.to_string()
}

#[test]
fn a_call_of_too_many_rows_says_how_many_the_model_takes() {
    let said = Breakdown::Crowd { rows: 9, most: 8 }.to_string();
    assert_eq!(said, "9 rows in one call, where this model takes 8: send fewer at once");
}

#[test]
fn a_folder_without_an_engine_says_how_engines_are_built() {
    let wanted = "no engine lies under rungs: `sift reader FOLDER` builds the engines of a reading folder, \
                  `sift-model engine` that of one package";
    assert_eq!(said(Vec::new()), wanted);
}

#[test]
fn a_room_that_is_lacking_is_said_in_gigabytes() {
    let said = roomless(2 << 30).to_string();
    let wanted = "it needs 2.2 GB of the GPU's memory with 0.6 GB left free beside it, and 1.0 GB are free";
    assert_eq!(said, wanted);
}

#[test]
fn engines_that_all_lack_room_say_what_the_smallest_needs() {
    let smallest = roomless(2 << 30).to_string();
    let refused = vec![refusal("large", roomless(8 << 30)), refusal("small", roomless(2 << 30))];
    assert_eq!(said(refused), format!("no engine under rungs fits this GPU now: of the smallest one, {smallest}"));
}

#[test]
fn engines_refused_for_more_than_room_are_each_named_with_why() {
    let lacking = roomless(2 << 30).to_string();
    let refused = vec![refusal("large", Breakdown::Number), refusal("small", roomless(2 << 30))];
    let wanted = format!(
        "every engine context under rungs was refused: large: the graph answered a value that is not a number; \
         small: {lacking}"
    );
    assert_eq!(said(refused), wanted);
}
