use std::path::Path;
use std::process::Command;

use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::engine::compile;

const QWEN: TinyModel = TinyModel::Qwen3;
const RECORD: &str = "engine.json";

fn shapes_asked(tools: &Path) -> Result<Vec<String>, std::io::Error> {
    let given = std::fs::read_to_string(tools.join("args.txt"))?;
    let kept = |line: &&str| line.starts_with("--optShapes=") || line.starts_with("--maxShapes=");
    Ok(given.lines().filter(kept).map(str::to_owned).collect())
}

#[test]
fn an_engine_of_a_lower_rung_takes_fewer_rows_and_says_so_beside_itself() -> Tested {
    let package = crate::recorded::made_in(QWEN, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let built = sift_infer::pack::engine_at(&folder, &builder, 16)?;
    let wanted =
        ["--optShapes=input_ids:16x256,attention_mask:16x256", "--maxShapes=input_ids:16x512,attention_mask:16x512"];
    assert_eq!(shapes_asked(tools.path())?, wanted);
    assert_eq!(std::fs::read_to_string(built.folder.join(RECORD))?, r#"{"rows":16,"tokens":512}"#);
    let small = sift_infer::pack::engine_at(&folder, &builder, 4)?;
    let tuned =
        ["--optShapes=input_ids:4x256,attention_mask:4x256", "--maxShapes=input_ids:4x512,attention_mask:4x512"];
    assert_eq!(shapes_asked(tools.path())?, tuned);
    let gpu = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1");
    assert_eq!((built.folder.clone(), small.folder.clone()), (gpu.join("16x512"), gpu.join("4x512")));
    assert_eq!(std::fs::read_to_string(built.folder.join(RECORD))?, r#"{"rows":16,"tokens":512}"#);
    assert_eq!(std::fs::read_to_string(small.folder.join(RECORD))?, r#"{"rows":4,"tokens":512}"#);
    Ok(())
}

#[test]
fn an_engine_built_without_a_rung_is_the_usual_one_and_a_number_that_is_no_rung_is_refused() -> Tested {
    let package = crate::recorded::made_in(QWEN, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let built = sift_infer::pack::engine(&folder, &builder)?;
    assert_eq!(std::fs::read_to_string(built.folder.join(RECORD))?, r#"{"rows":32,"tokens":512}"#);
    std::fs::remove_file(tools.path().join("args.txt"))?;
    let said = sift_infer::pack::engine_at(&folder, &builder, 5).err().map(|fault| fault.to_string());
    let wanted = "an engine of 5 rows is no size sift builds for this model: choose one of 4, 8, 16, 32";
    assert_eq!(said.as_deref(), Some(wanted));
    assert!(!tools.path().join("args.txt").exists(), "the builder was started");
    assert_eq!(std::fs::read_to_string(built.folder.join(RECORD))?, r#"{"rows":32,"tokens":512}"#);
    Ok(())
}

#[test]
fn the_record_of_a_model_of_long_rows_says_the_rows_the_engine_is_built_for() -> Tested {
    let package = crate::recorded::made_in(QWEN, 8_192)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let built = sift_infer::pack::engine_at(&folder, &builder, 32)?;
    assert_eq!(built.folder.file_name().and_then(|name| name.to_str()), Some("32x4096"));
    assert_eq!(std::fs::read_to_string(built.folder.join(RECORD))?, r#"{"rows":32,"tokens":4096}"#);
    Ok(())
}

#[test]
fn a_ranking_engine_has_the_rung_of_one_phrasing_beside_the_whole_call() -> Tested {
    let package = crate::recorded::made_in(TinyModel::Ranker, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let built = sift_infer::pack::engine_at(&folder, &builder, 20)?;
    let wanted =
        ["--optShapes=input_ids:20x384,attention_mask:20x384", "--maxShapes=input_ids:20x512,attention_mask:20x512"];
    assert_eq!(shapes_asked(tools.path())?, wanted);
    assert_eq!(std::fs::read_to_string(built.folder.join(RECORD))?, r#"{"rows":20,"tokens":512}"#);
    let said = sift_infer::pack::engine_at(&folder, &builder, 16).err().map(|fault| fault.to_string());
    let refused = "an engine of 16 rows is no size sift builds for this model: choose one of 20, 100";
    assert_eq!(said.as_deref(), Some(refused));
    let unasked = sift_infer::pack::engine(&folder, &builder)?;
    assert_eq!(unasked.folder, built.folder);
    let whole = sift_infer::pack::engine_at(&folder, &builder, 100)?;
    assert_eq!(std::fs::read_to_string(whole.folder.join(RECORD))?, r#"{"rows":100,"tokens":512}"#);
    Ok(())
}

#[test]
fn the_engine_command_takes_the_rung_as_its_rows() -> Tested {
    let package = crate::recorded::made_in(QWEN, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let run = |rows: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
        command.arg("engine").arg("--package").arg(&folder).arg("--builder").arg(&builder).arg("--rows").arg(rows);
        command.output()
    };
    let ran = run("8")?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let expected = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1").join("8x512");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), format!("{}\n", expected.display()));
    assert_eq!(std::fs::read_to_string(expected.join(RECORD))?, r#"{"rows":8,"tokens":512}"#);
    let refused = run("7")?;
    assert_eq!(refused.status.code(), Some(1));
    let said = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(said.contains("an engine of 7 rows is no size sift builds for this model"), "{said}");
    Ok(())
}
