use std::fs;

use sift_infer::prepared_parts::{line_parts, prepared_lines};
use sift_proto::calls::CallWork;
use sift_proto::page::Picture;
use sift_proto::worker::{ModelForm, ModelKind, WorkerNews};
use sift_testkit::runtime::shared;
use sift_testkit::tiny::TinyModel;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::layout_package::layout_bench;
use crate::line_package::{exchanged, lines_bench};
use crate::reading_decoder::bench;
use crate::rig::{model, model_folder};
use crate::routes::{RTX_PROVIDER, TENSORRT_PROVIDER};
use crate::talk::{HELD, graph_form, greeted, loading};
use crate::worker::{MADE_ANEW, place_under, prepared_under, with_libraries};

const NOT_HELD: &str = "the worker does not hold that model";
const OTHER_WORK: &str = "the model does not do the work that was asked of it";

fn refused(call: u64, reason: &str) -> WorkerNews {
    WorkerNews::Refused { call, reason: reason.to_owned() }
}

#[test]
fn a_page_model_is_opened_on_the_provider_and_what_had_been_prepared_of_it_is_prepared_anew() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let (lines, reading, describing) = (lines_bench()?, bench()?, describer_bench()?);
    let libraries = tempfile::tempdir()?;
    let plugin = libraries.path().join(RTX_PROVIDER);
    fs::write(&plugin, b"no library")?;
    let mut talk = with_libraries(libraries.path(), libraries.path())?;
    let kinds = [
        (ModelKind::Layout, layout.folder(), "layout", "layout.onnx"),
        (ModelKind::Lines, lines.folder(), "detector", "detector.onnx"),
        (ModelKind::Reading, reading.folder(), "sight", "sight.onnx"),
        (ModelKind::Describing, describing.folder(), "sight", "sight.onnx"),
    ];
    for (kind, folder, part, graph) in kinds {
        let prepared = place_under(&folder, part);
        fs::create_dir_all(&prepared)?;
        fs::write(prepared.join("context.onnx"), b"no context")?;
        let answered = talk.asked(&loading(HELD, kind, &folder, prepared_under(&folder), 0))?;
        let WorkerNews::Failed { call: 0, model: HELD, reason } = answered else {
            return Err(format!("not failed: {answered:?}").into());
        };
        let told = reason.contains(&format!("{graph}: ")) && reason.contains(&plugin.display().to_string());
        assert!(reason.starts_with("the runtime failed: ") && told, "{kind:?}: {reason}");
        assert!(reason.ends_with(MADE_ANEW), "{kind:?}: {reason}");
        assert!(folder.join("engines").exists() && !prepared.exists(), "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_line_model_whose_strips_are_of_another_height_is_not_opened_on_the_provider() -> Tested {
    let bench = lines_bench()?;
    let higher = exchanged(&bench, "package.json", "\"strip\":64", "\"strip\":48")?;
    let refused = prepared_lines(shared()?, &higher, &line_parts(&bench.folder())).err().map(|fault| fault.to_string());
    let high = "the graph answered a shape sift cannot read: the recogniser reads lines 48 pixels high, where sift \
                cuts 64";
    assert_eq!(refused.as_deref(), Some(high));
    Ok(())
}

#[test]
fn a_model_of_any_kind_over_a_folder_that_holds_no_engine_is_failed_with_why() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let (lines, reading, describing) = (lines_bench()?, bench()?, describer_bench()?);
    let (rows, package, _loaded) = model(TinyModel::Qwen3)?;
    let libraries = tempfile::tempdir()?;
    fs::write(libraries.path().join(TENSORRT_PROVIDER), b"no library")?;
    let mut talk = with_libraries(libraries.path(), libraries.path())?;
    let rungs = tempfile::tempdir()?;
    let form = ModelForm::Engine { folder: rungs.path().to_string_lossy().into_owned() };
    let kinds = [
        (ModelKind::Layout, layout.folder()),
        (ModelKind::Lines, lines.folder()),
        (ModelKind::Reading, reading.folder()),
        (ModelKind::Describing, describing.folder()),
        (ModelKind::Embedding, model_folder(&rows, &package)),
    ];
    for (kind, folder) in kinds {
        let answered = talk.asked(&loading(HELD, kind, &folder, form.clone(), 0))?;
        let WorkerNews::Failed { call: 0, model: HELD, reason } = answered else {
            return Err(format!("not failed: {answered:?}").into());
        };
        let why = "the record beside this engine cannot be used, as it is missing: build the engine again with \
                   `sift-model engine`";
        assert_eq!(reason, why, "{kind:?}");
    }
    Ok(())
}

#[test]
fn an_outline_asked_of_a_model_that_outlines_nothing_is_refused_and_it_stays_loaded() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let path = model_folder(&folder, &package);
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Embedding, &path)?;
    talk.loaded(2, ModelKind::Layout, &layout.folder())?;
    let page = Picture::new(8, 8, vec![0; 8 * 8 * 3])?;
    let outline = |lines| CallWork::Outline { pages: vec![page.clone()], lines };
    assert_eq!(talk.call(1, HELD, outline(None))?, refused(1, OTHER_WORK));
    assert_eq!(talk.call(2, 2, outline(Some(HELD)))?, refused(2, NOT_HELD));
    talk.answered(3, HELD, CallWork::Encode { rows: vec![vec![1]] })?;
    let answered = talk.asked(&loading(3, ModelKind::Embedding, &path, graph_form(), 0))?;
    assert!(matches!(answered, WorkerNews::Loaded { model: 3, .. }), "{answered:?}");
    Ok(())
}
