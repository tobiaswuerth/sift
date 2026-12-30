use std::path::Path;
use std::process::Command;

use sift_infer::batching::ReaderBatching;
use sift_infer::describer::describing_on_engines;
use sift_infer::reader_engines::{DESCRIBING_RUNGS, ENGINE_PARTS, EnginePart, ReaderBoxes, rows_among};
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::package::Device;
use sift_model::rung::Rung;

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::engine_records::{NO_ENGINES_HERE, UNRECORDED, rung_at};

const SIGHT_LEAST: &str = "--minShapes=patches:1x4x12,places:1x4x2,real:1x4\n";
const SIGHT_MOST: &str = "--maxShapes=patches:1x144x12,places:1x144x2,real:1x144\n";
const STEP_HELD: &str =
    "--maxShapes=input_ids:2x1,features:2x1x32,pictured:2x1,positions:3x2x1,real:2x1131,at:1,ok0:2x2x16x1130,";
const SEATED_FRESH: &str = "fk1:2x2x16x106,fv1:2x2x106x16,padding_fresh:1130,seats_taken:2x1\n";

#[test]
fn the_engine_command_builds_a_describing_package_s_six_engines_for_its_pictures_and_seats() -> Tested {
    let bench = describer_bench()?;
    let decoder = bench.package.files(Device::Cpu).decoder;
    let folder = decoder.parent().and_then(Path::parent).ok_or("the describer's package has no folder")?;
    let tools = tempfile::tempdir()?;
    let builder = crate::engine::compile(tools.path(), "ok")?;
    let built = |rows: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
        command.arg("engine").arg("--package").arg(folder).arg("--builder").arg(&builder);
        command.args(rows.map(|rows| ["--rows", rows]).into_iter().flatten()).output()
    };
    let ran = built(None)?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let rung = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1").join("2x106");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), format!("{}\n", rung.display()));
    assert_eq!(std::fs::read_to_string(rung.join("engine.json"))?, "{\"rows\":2,\"tokens\":106}");
    for part in ENGINE_PARTS.map(EnginePart::folder) {
        assert_eq!(std::fs::read(rung.join(part).join("engine.plan"))?, b"engine bytes", "{part}");
        let context = std::fs::read(rung.join(part).join("context.onnx"))?;
        assert!(String::from_utf8_lossy(&context).contains("EPContext"), "{part}");
    }
    let calls = std::fs::read_to_string(tools.path().join("calls.txt"))?;
    assert_eq!(calls.matches("--onnx=").count(), 6);
    assert!(!calls.contains("taps:") && !calls.contains("shares:"), "{calls}");
    for shapes in [SIGHT_LEAST, SIGHT_MOST, STEP_HELD, SEATED_FRESH] {
        assert!(calls.contains(shapes), "{shapes} is not among {calls}");
    }
    let refused = built(Some("4"))?;
    let none = "sift-model: an engine of 4 rows is no size sift builds for this model: choose one of 1, 2\n";
    assert_eq!((refused.status.code(), String::from_utf8_lossy(&refused.stderr).as_ref()), (Some(1), none));
    assert_eq!(built(Some("1"))?.status.code(), Some(0));
    Ok(())
}

#[test]
fn the_boxes_of_a_describer_s_engines_follow_from_its_recipe() -> Tested {
    let bench = describer_bench()?;
    let tiny = ReaderBoxes::describing(bench.package.recipe(), 2);
    assert_eq!((tiny.prompt, tiny.patches, tiny.block), (106, 144, 4));
    let published = DescribingRecipe { patch: 14, longest: 1540, most_words: 2048, ..bench.package.recipe().clone() };
    let large = ReaderBoxes::describing(&published, 2);
    let wanted = ReaderBoxes {
        rows: 2,
        prompt_rows: 2,
        prompt: 3144,
        held: 4168,
        room: 16,
        pictures: 1,
        patches: 12_100,
        block: 4,
    };
    assert_eq!(large, wanted);
    assert_eq!(large.rung(), Rung { rows: 2, tokens: 3144 });
    let short = DescribingRecipe { most_words: 100, ..published.clone() };
    assert_eq!(ReaderBoxes::describing(&short, 1).held, 3244);
    let odd = DescribingRecipe { longest: 1550, ..published };
    assert_eq!(ReaderBoxes::describing(&odd, 1).patches, 56 * 56 * 4);
    let seated = ReaderBatching::on_engines(&large, &sift_testkit::runtime::shared()?.staffed(3));
    assert_eq!([seated.rows, seated.sight_rows, seated.prompt_rows, seated.room], [2, 1, 2, 16]);
    assert_eq!(seated.hands, 3);
    let asked = [None, Some(1), Some(2), Some(3)].map(|rows| rows_among(&DESCRIBING_RUNGS, rows));
    assert_eq!(asked, [Some(2), Some(1), Some(2), None]);
    Ok(())
}

#[test]
fn a_describer_s_engines_are_taken_only_under_a_record_that_holds_its_prompts() -> Tested {
    let bench = describer_bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let decoder = bench.package.files(Device::Cpu).decoder;
    let folder = decoder.parent().and_then(Path::parent).ok_or("the describer's package has no folder")?;
    let parts = ENGINE_PARTS.map(EnginePart::folder);
    let said = |rung: &Path| {
        describing_on_engines(runtime, &bench.package, rung).map(|_| ()).map_err(|refused| refused.to_string())
    };
    let bare = rung_at(folder, "2x16", "", &parts)?;
    assert_eq!(said(&bare), Err(UNRECORDED.to_owned()));
    let short = rung_at(folder, "2x8", "{\"rows\":2,\"tokens\":8}", &parts)?;
    let cut = "the record beside this engine cannot be used, as it says prompts of 8 tokens, where one of this model \
               has up to 106: build the engine again with `sift-model engine`";
    assert_eq!(said(&short), Err(cut.to_owned()));
    let right = rung_at(folder, "2x106", "{\"rows\":2,\"tokens\":106}", &parts)?;
    assert_eq!(said(&right), Err(NO_ENGINES_HERE.to_owned()));
    Ok(())
}
