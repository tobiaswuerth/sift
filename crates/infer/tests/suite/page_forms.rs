use std::fs;

use sift_proto::calls::CallWork;
use sift_proto::page::Picture;
use sift_proto::worker::{ModelForm, ModelKind, WorkerNews};
use sift_testkit::tiny::TinyModel;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::layout_package::layout_bench;
use crate::line_package::lines_bench;
use crate::reading_decoder::bench;
use crate::rig::{model, model_folder};
use crate::routes::{RTX_PROVIDER, TENSORRT_PROVIDER};
use crate::talk::{HELD, graph_form, greeted, loading};
use crate::worker::with_libraries;

const NOT_HELD: &str = "the worker does not hold that model";
const OTHER_WORK: &str = "the model does not do the work that was asked of it";

fn refused(call: u64, reason: &str) -> WorkerNews {
    WorkerNews::Refused { call, reason: reason.to_owned() }
}

#[test]
fn a_model_of_lines_reading_or_describing_is_refused_on_the_rtx_provider() -> Tested {
    let (lines, reading, describing) = (lines_bench()?, bench()?, describer_bench()?);
    let libraries = tempfile::tempdir()?;
    fs::write(libraries.path().join(RTX_PROVIDER), b"no library")?;
    let mut talk = with_libraries(libraries.path(), libraries.path())?;
    let kinds = [
        (ModelKind::Lines, lines.folder()),
        (ModelKind::Reading, reading.folder()),
        (ModelKind::Describing, describing.folder()),
    ];
    for (kind, folder) in kinds {
        let answered = talk.asked(&loading(HELD, kind, &folder, ModelForm::Prepared, 0))?;
        let reason = "only a model that embeds or ranks runs on the RTX provider".to_owned();
        assert_eq!(answered, WorkerNews::Failed { call: 0, model: HELD, reason }, "{kind:?}");
    }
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
