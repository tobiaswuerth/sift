use std::path::Path;
use std::process::Command;

use sift_infer::line_reader::LinesReader;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::binary::{hello, run};
use crate::layout_package::layout_bench;
use crate::line_package::lines_bench;
use crate::reading_decoder::bench;
use crate::reading_rungs::{NO_ENGINES_HERE, UNRECORDED, rung_at};

const LINE_PARTS: [&str; 2] = ["detector", "recogniser"];
const LINE_RECORD: &str = "{\"rows\":64,\"tokens\":8192}";
const SHEETS: &str = "--minShapes=x:1x1x32x32\n--optShapes=x:1x1x1024x768\n--maxShapes=x:1x1x2560x2560\n";
const STRIPS: &str = "--minShapes=x:1x1x64x4,w:1\n--optShapes=x:16x1x64x512,w:16\n--maxShapes=x:64x1x64x8192,w:64\n";

#[test]
fn the_engine_command_builds_a_line_model_s_two_engines_for_every_sheet_and_strip() -> Tested {
    let bench = lines_bench()?;
    let folder = bench.folder();
    let tools = tempfile::tempdir()?;
    let builder = crate::engine::compile(tools.path(), "ok")?;
    let built = |rows: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
        command.arg("engine").arg("--package").arg(&folder).arg("--builder").arg(&builder);
        command.args(rows.map(|rows| ["--rows", rows]).into_iter().flatten()).output()
    };
    let ran = built(None)?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let rung = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1").join("64x8192");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), format!("{}\n", rung.display()));
    assert_eq!(std::fs::read_to_string(rung.join("engine.json"))?, LINE_RECORD);
    for (part, [given, told]) in LINE_PARTS.into_iter().zip([["height", "dist"], ["strips", "chosen"]]) {
        let held = rung.join(part);
        assert_eq!(std::fs::read(held.join("engine.plan"))?, b"engine bytes", "{part}");
        let context = std::fs::read(held.join("context.onnx"))?;
        let text = String::from_utf8_lossy(&context);
        assert!(text.contains("EPContext") && text.contains("engine.plan"), "{part}: {text}");
        assert!(text.contains(given) && text.contains(told), "{part}: {text}");
    }
    let calls = std::fs::read_to_string(tools.path().join("calls.txt"))?;
    let said = calls.replace(&folder.display().to_string(), "PACKAGE/").replace('\\', "/").replace("//", "/");
    let pieces = bench.package.pieces();
    for (graph, shapes) in [(&pieces.detector, SHEETS), (&pieces.recogniser, STRIPS)] {
        let name = graph.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
        let asked = format!("--onnx=PACKAGE/{name}\n--stronglyTyped\n");
        assert!(said.contains(&asked) && said.contains(shapes), "{name}: {said}");
    }
    assert_eq!(said.matches("--onnx=").count(), 2);
    let refused = built(Some("3"))?;
    let none = "sift-model: an engine of 3 rows is no size sift builds for this model: choose one of 64\n";
    assert_eq!((refused.status.code(), String::from_utf8_lossy(&refused.stderr).as_ref()), (Some(1), none));
    assert_eq!(built(Some("64"))?.status.code(), Some(0));
    let again = sift_infer::pack::engine(&folder, &builder)?;
    let shown = rung.join("recogniser");
    assert_eq!((again.folder, again.engine), (rung, shown.join("engine.plan")));
    assert_eq!(again.context, shown.join("context.onnx"));
    Ok(())
}

#[test]
fn a_line_model_s_engines_are_taken_only_under_a_record_of_their_size() -> Tested {
    let bench = lines_bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let folder = bench.folder();
    let said = |rung: &Path| {
        LinesReader::on_engines(runtime, &bench.package, rung).map(|_| ()).map_err(|refused| refused.to_string())
    };
    let bare = rung_at(&folder, "64x16", "", &LINE_PARTS)?;
    assert_eq!(said(&bare), Err(UNRECORDED.to_owned()));
    let sized = "the record beside this engine cannot be used, as it says 8 lines of 64 pixels, where a line model's \
                 engines take 64 of 8192: build the engine again with `sift-model engine`";
    let other = rung_at(&folder, "8x64", "{\"rows\":8,\"tokens\":64}", &LINE_PARTS)?;
    assert_eq!(said(&other), Err(sized.to_owned()));
    let right = rung_at(&folder, "64x8192", LINE_RECORD, &LINE_PARTS)?;
    assert_eq!(said(&right), Err(NO_ENGINES_HERE.to_owned()));
    Ok(())
}

#[test]
fn a_reading_worker_on_the_engine_route_wants_the_line_model_s_engines_too() -> Tested {
    let (reading, layout, lines) = (bench()?, layout_bench(PLAN_SIDE, CellScores::Varied)?, lines_bench()?);
    let (reader, lettered) = (reading.folder(), lines.folder());
    let given = [layout.folder(), lettered.clone()].map(|folder| folder.to_string_lossy().into_owned());
    let [beside, letters] = given.each_ref().map(String::as_str);
    let asked = ["--layout", beside, "--lines", letters, "--device", "tensorrt"];
    let none = run(&reader, &asked, &[hello("")])?;
    let engines = lettered.join("engines");
    let nowhere = format!(
        "sift-model: no engine lies under {}: `sift reader FOLDER` builds the engines of a reading folder, `sift-model engine` that of one package\n",
        engines.display()
    );
    assert_eq!((none.code, none.errors), (Some(1), nowhere));
    rung_at(&lettered, "64x8192", LINE_RECORD, &LINE_PARTS)?;
    let refused = run(&reader, &asked, &[hello("")])?;
    let every = format!("sift-model: every engine context under {} was refused: ", engines.display());
    assert_eq!(refused.code, Some(1));
    assert!(refused.errors.starts_with(&every) && refused.errors.contains(NO_ENGINES_HERE), "{}", refused.errors);
    Ok(())
}
