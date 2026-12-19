use std::path::Path;

use sift_infer::session::Runtime;
use sift_testkit::runtime::library;

use crate::Tested;
use crate::graph::{expected, written};

const NEAR: f32 = 1e-6;

fn runtime() -> Result<Runtime, Box<dyn std::error::Error>> {
    let Some(path) = library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    Ok(Runtime::open(&path)?)
}

fn apart(found: &[f32], wanted: &[f32]) -> f32 {
    found.iter().zip(wanted).map(|(one, other)| (one - other).abs()).fold(0.0, f32::max)
}

#[test]
fn the_pinned_runtime_opens_from_the_path_the_gate_names() -> Tested {
    let Some(path) = library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    let opened = Runtime::open(&path).map(|_| "opened").map_err(|breakdown| breakdown.to_string());
    assert_eq!(opened, Ok("opened"));
    Ok(())
}

#[test]
fn a_runtime_library_that_does_not_exist_is_refused_with_its_path() {
    let missing = Path::new("no-such-folder/onnxruntime.dll");
    let refused = Runtime::open(missing).err().map(|breakdown| breakdown.to_string());
    let said = refused
        .as_deref()
        .map(|text| text.starts_with("the runtime library no-such-folder/onnxruntime.dll cannot be loaded: "));
    assert_eq!(said, Some(true), "{refused:?}");
}

#[test]
fn rows_of_ids_become_the_vectors_the_graph_computes() -> Tested {
    let folder = tempfile::tempdir()?;
    let mut session = runtime()?.cpu(&written(folder.path())?, 1)?;
    let rows = vec![vec![1, 2, 3], vec![7], vec![0, 4, 5, 6, 2]];
    let found = session.embed(&rows)?;
    let gaps: Vec<bool> = found
        .iter()
        .zip(&rows)
        .map(|(vector, row)| expected(row).map(|wanted| apart(vector, &wanted) < NEAR))
        .collect::<Result<_, _>>()?;
    assert_eq!((found.len(), gaps), (3, vec![true, true, true]));
    Ok(())
}

#[test]
fn padding_a_row_to_the_longest_of_its_batch_changes_nothing() -> Tested {
    let folder = tempfile::tempdir()?;
    let mut session = runtime()?.cpu(&written(folder.path())?, 1)?;
    let alone = session.embed(&[vec![1, 2]])?;
    let beside = session.embed(&[vec![1, 2], vec![3, 4, 5, 6, 7]])?;
    let first = beside.first().map(Vec::as_slice).unwrap_or_default();
    assert_eq!(alone.first().map(|vector| apart(vector, first) < NEAR), Some(true));
    Ok(())
}

#[test]
fn an_empty_batch_is_answered_without_a_run_and_an_empty_row_is_refused() -> Tested {
    let folder = tempfile::tempdir()?;
    let mut session = runtime()?.cpu(&written(folder.path())?, 1)?;
    assert_eq!(session.embed(&[])?, Vec::<Vec<f32>>::new());
    let refused = session.embed(&[vec![1], Vec::new()]).err().map(|breakdown| breakdown.to_string());
    assert_eq!(refused.as_deref(), Some("a row holds no token: every row needs at least one"));
    Ok(())
}
