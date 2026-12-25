use std::path::{Path, PathBuf};
use std::process::Command;

use sift_infer::reader_engines::{ENGINE_PARTS, EnginePart, READING_RUNGS, ReaderBoxes, rows_among};
use sift_model::package::Device;
use sift_model::reading_recipe::ReadingRecipe;
use sift_model::rung::Rung;

use crate::Tested;
use crate::engine::compile;
use crate::reading_decoder::{Bench, bench};

fn folder_of(bench: &Bench) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let decoder = bench.package.files(Device::Gpu).decoder;
    Ok(decoder.parent().and_then(Path::parent).ok_or("a package folder")?.to_owned())
}

fn built(folder: &Path, builder: &Path, rows: Option<&str>) -> Result<std::process::Output, std::io::Error> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("engine").arg("--package").arg(folder).arg("--builder").arg(builder);
    command.args(rows.map(|rows| ["--rows", rows]).into_iter().flatten()).output()
}

#[test]
fn the_engine_command_builds_the_six_engines_of_a_reading_package_under_its_rung() -> Tested {
    let bench = bench()?;
    let folder = folder_of(&bench)?;
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let ran = built(&folder, &builder, None)?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let rung = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1").join("8x320");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), format!("{}\n", rung.display()));
    assert_eq!(std::fs::read_to_string(rung.join("engine.json"))?, "{\"rows\":8,\"tokens\":320}");
    for part in ENGINE_PARTS {
        let held = rung.join(part.folder());
        assert_eq!(std::fs::read(held.join("engine.plan"))?, b"engine bytes", "{part:?}");
        let context = std::fs::read(held.join("context.onnx"))?;
        let text = String::from_utf8_lossy(&context);
        assert!(text.contains("EPContext") && text.contains("engine.plan") && text.contains("89"), "{part:?}");
    }
    let calls = std::fs::read_to_string(tools.path().join("calls.txt"))?;
    let said = calls.replace(&folder.display().to_string(), "PACKAGE").replace('\\', "/");
    assert_eq!(said, expected_calls());
    Ok(())
}

const ROOM: u32 = 16;

fn block(name: &str, rows: u32, length: u32) -> String {
    let layer = |number: u32| format!("{name}k{number}:{rows}x2x16x{length},{name}v{number}:{rows}x2x{length}x16");
    format!("{},{}", layer(0), layer(1))
}

fn fed(rows: u32, tokens: u32, held: u32) -> String {
    let grid = format!("{rows}x{tokens}");
    format!("input_ids:{grid},features:{grid}x32,pictured:{grid},positions:3x{grid},real:{rows}x{held},at:1")
}

fn seen(rows: u32, patches: u32) -> String {
    let grid = format!("{rows}x{patches}");
    format!("patches:{grid}x12,taps:{grid}x4,shares:{grid}x4,places:{grid}x2,real:{grid}")
}

fn decoding(rows: u32, tokens: u32, old: u32) -> String {
    format!("{},{},{}", fed(rows, tokens, old.saturating_add(tokens)), block("o", rows, old), block("r", rows, ROOM))
}

fn folding(sizes: [u32; 2], counts: [u32; 2]) -> String {
    let ([rows, old], [padding, dropped]) = (sizes, counts);
    format!("{},{},padding_old:{padding},dropped:{dropped}", block("o", rows, old), block("r", rows, ROOM))
}

fn seating(held: [u32; 2], fresh: [u32; 2], padding: u32) -> String {
    let ([rows, old], [seats, tokens]) = (held, fresh);
    format!("{},{},padding_fresh:{padding},seats_taken:{seats}x1", block("o", rows, old), block("f", seats, tokens))
}

struct Call {
    part: &'static str,
    graph: &'static str,
    shapes: [String; 3],
}

fn expected_calls() -> String {
    let both = |first: String, second: String| format!("{first},{second}");
    let calls = [
        Call { part: "sight", graph: "sight/sight.onnx", shapes: [seen(1, 4), seen(4, 1024), seen(4, 1024)] },
        Call {
            part: "prompt",
            graph: "decoder.onnx",
            shapes: [decoding(1, 1, 1), decoding(8, 256, 1), decoding(8, 320, 1)],
        },
        Call {
            part: "step",
            graph: "decoder.onnx",
            shapes: [decoding(1, 1, 1), decoding(64, 1, 512), decoding(64, 1, 4416)],
        },
        Call {
            part: "fold",
            graph: "fold.onnx",
            shapes: [folding([1, 1], [1, 1]), folding([64, 512], [1, 1]), folding([64, 4416], [320, 4416])],
        },
        Call {
            part: "stack",
            graph: "stack.onnx",
            shapes: [
                both(block("o", 1, 1), block("f", 1, 1)),
                both(block("o", 32, 256), block("f", 8, 256)),
                both(block("o", 64, 320), block("f", 8, 320)),
            ],
        },
        Call {
            part: "seat",
            graph: "seat.onnx",
            shapes: [
                seating([1, 1], [1, 1], 1),
                seating([64, 512], [8, 256], 256),
                seating([64, 4416], [64, 320], 4416),
            ],
        },
    ];
    let written = |call: &Call| {
        let [least, usual, most] = &call.shapes;
        let begun = format!("--onnx=PACKAGE/graphs.gpu/{}\n--stronglyTyped\n--builderOptimizationLevel=3", call.graph);
        let shaped = format!("--minShapes={least}\n--optShapes={usual}\n--maxShapes={most}");
        let ended = format!("--saveEngine=PACKAGE/engines/.building/0/{}/engine.plan\n--skipInference", call.part);
        format!("{begun}\n{shaped}\n{ended}\n\n")
    };
    calls.iter().map(written).collect()
}

#[test]
fn a_reading_package_is_built_for_the_rows_it_offers_only() -> Tested {
    let bench = bench()?;
    let folder = folder_of(&bench)?;
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let refused = built(&folder, &builder, Some("3"))?;
    assert_eq!(refused.status.code(), Some(1));
    let said = "sift-model: an engine of 3 rows is no size sift builds for this model: choose one of 1, 2, 4, 8\n";
    assert_eq!(String::from_utf8_lossy(&refused.stderr), said);
    let small = built(&folder, &builder, Some("2"))?;
    assert_eq!(small.status.code(), Some(0), "{}", String::from_utf8_lossy(&small.stderr));
    assert!(String::from_utf8_lossy(&small.stdout).trim_end().ends_with("2x320"));
    let chosen = [None, Some(3), Some(2)].map(|asked| rows_among(&READING_RUNGS, asked));
    assert_eq!(chosen, [Some(8), None, Some(2)]);
    assert_eq!(READING_RUNGS, [1, 2, 4, 8]);
    Ok(())
}

#[test]
fn the_boxes_of_a_reader_s_engines_follow_from_its_recipe() -> Tested {
    let bench = bench()?;
    let tiny = ReaderBoxes::of(bench.package.recipe(), 8);
    let wanted = ReaderBoxes {
        rows: 64,
        prompt_rows: 8,
        prompt: 320,
        held: 4416,
        room: 16,
        pictures: 4,
        patches: 1024,
        block: 4,
    };
    assert_eq!(tiny, wanted);
    let published = ReadingRecipe { patch: 14, most_pixels: 1_003_520, ..bench.package.recipe().clone() };
    let large = ReaderBoxes::of(&published, 4);
    assert_eq!((large.prompt, large.held, large.patches), (1344, 5440, 5120));
    assert_eq!(large.rung(), Rung { rows: 4, tokens: 1344 });
    let folders = ENGINE_PARTS.map(EnginePart::folder);
    assert_eq!(folders, ["sight", "prompt", "step", "fold", "stack", "seat"]);
    Ok(())
}
