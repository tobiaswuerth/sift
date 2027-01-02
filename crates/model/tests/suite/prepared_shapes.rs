use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sift_model::formula::Purpose;
use sift_model::prepared_shapes::{
    CallFilling, GraphTaken, RowsShape, ShapeRange, ShapesAsked, ranged, row_shapes, shapes_hash,
};
use sift_model::profile::{Compiler, profile};
use sift_model::rung::Rung;
use sift_model::supplied::runtime_library;

const MOST: Rung = Rung { rows: 64, tokens: 4_096 };

fn sizes(purpose: Purpose, most: Rung, compiler: Compiler) -> [[u32; 2]; 3] {
    let found = profile(purpose, most, compiler);
    [found.smallest, found.optimal, found.largest].map(|size| [size.rows, size.tokens])
}

#[test]
fn each_compiler_is_told_the_smallest_the_usual_and_the_largest_call_of_a_model() {
    let fewest = [1, 8];
    for (purpose, compiler, usual) in [
        (Purpose::Embedding, Compiler::TensorRt, [16, 256]),
        (Purpose::Ranking, Compiler::TensorRt, [20, 384]),
        (Purpose::Embedding, Compiler::Rtx, [64, 256]),
        (Purpose::Ranking, Compiler::Rtx, [64, 256]),
    ] {
        assert_eq!(sizes(purpose, MOST, compiler), [fewest, usual, [64, 4_096]], "{purpose:?} {compiler:?}");
    }
    let small = Rung { rows: 4, tokens: 6 };
    assert_eq!(sizes(Purpose::Ranking, small, Compiler::TensorRt), [[1, 6], [4, 6], [4, 6]]);
    let narrowed = ranged(profile(Purpose::Embedding, MOST, Compiler::TensorRt).narrowed(8));
    let ShapeRange { least, usual, most } = narrowed;
    let written = ["1x8", "8x256", "8x4096"].map(|size| format!("input_ids:{size},attention_mask:{size}"));
    assert_eq!([least, usual, most], written);
}

#[test]
fn the_shapes_of_a_model_of_rows_are_those_of_its_searches_and_then_those_of_its_bulk_calls_each_once() {
    let ShapesAsked { ahead, .. } = row_shapes(Purpose::Embedding, MOST);
    let (searched, bulk) = ahead.split_at(63);
    let lone = searched.iter().take_while(|shape| shape.rows == 1).count();
    assert_eq!((lone, searched.len(), bulk.len()), (28, 63, 80));
    assert!(searched.iter().all(|shape| shape.rows == 1 || shape.rows * shape.tokens <= 2_560), "{searched:?}");
    assert!(bulk.iter().all(|shape| shape.rows == (4_096 / shape.tokens).min(64)), "{bulk:?}");
    let ranking = row_shapes(Purpose::Ranking, Rung { rows: 64, tokens: 512 }).ahead;
    let wanted: Vec<RowsShape> = [5, 10, 15, 20]
        .iter()
        .flat_map(|rows| (1..5).map(|step| RowsShape { rows: *rows, tokens: step * 128 }))
        .collect();
    assert_eq!(ranking, wanted);
}

#[test]
fn a_call_is_full_at_its_area_within_its_rows_and_holds_one_row_at_least() {
    let filling = CallFilling { area: 2_560, steps: [1, 5, 20, 20] };
    let full = [16, 256, 2_560, 4_096, 0].map(|tokens| filling.full(tokens, 20));
    assert_eq!(full, [20, 10, 1, 1, 1]);
}

#[test]
fn another_part_range_or_shape_is_another_hash() {
    let ShapesAsked { parts, ahead } = row_shapes(Purpose::Embedding, MOST);
    let hash = shapes_hash(&parts, &ahead);
    let fewer: Vec<RowsShape> = ahead.iter().skip(1).copied().collect();
    let range = |most: &str| {
        let range = ShapeRange { least: "1x8".to_owned(), usual: "8x8".to_owned(), most: most.to_owned() };
        BTreeMap::from([("rows", GraphTaken::Between(range))])
    };
    let singly = |left| BTreeMap::from([("rows", GraphTaken::Singly { side: "batch", left })]);
    let others = [
        shapes_hash(&parts, &fewer),
        shapes_hash(&range("9x9"), &ahead),
        shapes_hash(&range("9x8"), &ahead),
        shapes_hash(&singly("MaxPool"), &ahead),
        shapes_hash(&singly("Pool"), &ahead),
    ];
    let mut all = vec![hash];
    all.extend(others);
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 6);
    assert_eq!(shapes_hash(&parts, &ahead), hash);
}

#[test]
fn the_runtime_is_taken_from_the_libraries_where_it_lies_there_and_else_from_its_own_folder() {
    let (brought, own) = (Some(Path::new("libraries")), Some(Path::new("runtime")));
    let found = |libraries, runtime, lies: bool| {
        let library = runtime_library(libraries, runtime, Path::new("programs/sift"), |_library| lies);
        library.parent().map(Path::to_owned)
    };
    let folder = |name: &str| Some(PathBuf::from(name));
    assert_eq!(found(brought, own, true), folder("libraries"));
    assert_eq!(found(brought, own, false), folder("runtime"));
    assert_eq!(found(None, own, true), folder("runtime"));
    assert_eq!(found(brought, None, false), folder("programs"));
}
