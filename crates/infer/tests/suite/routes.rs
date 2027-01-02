use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use sift_infer::prepared_parts::row_parts;
use sift_infer::session::opening::PreparedParts;
use sift_infer::session::provider::RtxProvider;
use sift_infer::session::shapes_met::AsideTold;
use sift_infer::session::{Breakdown, Preparing, RowSessions, RowsPreparing, Runtime, check_provider};
use sift_model::libraries::ModelRoute;
use sift_model::package::Device;
use sift_testkit::runtime::library;

use crate::Tested;
use crate::graph;
use crate::session::{Fixture, embedding, refusal, runtime};

#[cfg(windows)]
pub(crate) const RTX_PROVIDER: &str = "onnxruntime_providers_nv_tensorrt_rtx.dll";
#[cfg(unix)]
pub(crate) const RTX_PROVIDER: &str = "libonnxruntime_providers_nv_tensorrt_rtx.so";
#[cfg(windows)]
pub(crate) const TENSORRT_PROVIDER: &str = "onnxruntime_providers_tensorrt.dll";
#[cfg(unix)]
pub(crate) const TENSORRT_PROVIDER: &str = "libonnxruntime_providers_tensorrt.so";

fn prepared_on(runtime: &Runtime, fixture: &Fixture, parts: &PreparedParts) -> Result<RowSessions, Breakdown> {
    let (told, searched) = (&|_| (), &AsideTold::default());
    runtime.prepared(&fixture.package, &RowsPreparing { parts, preparing: Preparing::Kept, told, searched })
}

fn context_at(fixture: &Fixture, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let at = fixture.folder.join("engines").join(name);
    fs::create_dir_all(&at)?;
    fs::write(at.join("context.onnx"), graph::pooled()?)?;
    fs::write(at.join("engine.plan"), b"a plan beside its context")?;
    fs::write(at.join("engine.json"), br#"{"rows":16,"tokens":65536}"#)?;
    Ok(at)
}

#[test]
fn an_engine_without_a_usable_record_of_its_size_is_refused_with_the_way_out() -> Tested {
    let fixture = embedding()?;
    let engine = context_at(&fixture, "a-gpu")?;
    let record = engine.join("engine.json");
    let recorded = refusal(runtime()?.engine(&fixture.package, &engine))?;
    assert!(!recorded.contains("the record beside this engine"), "{recorded}");
    let longest = fixture.package.formula().longest_row();
    let short = longest.checked_sub(1).ok_or("a model of rows of one token")?;
    let cases = [
        (None, String::from("is missing")),
        (Some(String::from(r#"{"rows":16}"#)), String::from("lacks `tokens`")),
        (
            Some(format!(r#"{{"rows":16,"tokens":{short}}}"#)),
            format!("says rows of {short} tokens, where a row of this model holds up to {longest}"),
        ),
    ];
    for (written, what) in cases {
        fs::remove_file(&record)?;
        written.map_or(Ok(()), |text| fs::write(&record, text))?;
        let said = refusal(runtime()?.engine(&fixture.package, &engine))?;
        let wanted = format!(
            "the record beside this engine cannot be used, as it {what}: build the engine again with `sift-model \
             engine`"
        );
        assert_eq!(said, wanted);
        fs::write(&record, b"again")?;
    }
    fs::write(&record, format!(r#"{{"rows":16,"tokens":{longest}}}"#))?;
    let exact = refusal(runtime()?.engine(&fixture.package, &engine))?;
    assert!(!exact.contains("the record beside this engine"), "{exact}");
    Ok(())
}

#[test]
fn the_rtx_route_takes_its_provider_from_the_folder_of_its_libraries_or_from_beside_the_runtime() -> Tested {
    let fixture = embedding()?;
    let beside = library().and_then(|library| Some(library.parent()?.to_owned())).ok_or("the runtime's folder")?;
    let brought = tempfile::tempdir()?;
    let given = runtime()?.provided(brought.path(), Arc::new(RtxProvider::default()));
    let parts = row_parts(fixture.package.formula(), &fixture.folder.join("prepared"));
    for (runtime, folder) in [(runtime()?, beside.as_path()), (&given, brought.path())] {
        let said = refusal(prepared_on(runtime, &fixture, &parts))?;
        assert!(said.starts_with("the runtime failed: "), "{said}");
        assert!(said.contains(&folder.join(RTX_PROVIDER).display().to_string()), "{said}");
    }
    Ok(())
}

#[test]
fn a_route_whose_provider_is_not_in_the_folder_is_refused_before_anything_is_loaded() -> Tested {
    let folder = tempfile::tempdir()?;
    for (route, provider) in [(ModelRoute::Rtx, RTX_PROVIDER), (ModelRoute::TensorRt, TENSORRT_PROVIDER)] {
        let path = folder.path().join(provider);
        let said = check_provider(route, folder.path()).err().map(|breakdown| breakdown.to_string());
        let wanted = format!(
            "the runtime library {} cannot be loaded: it is not there: `sift setup` brings the libraries of a route",
            path.display()
        );
        assert_eq!(said, Some(wanted));
        fs::write(&path, b"a provider")?;
        check_provider(route, folder.path())?;
    }
    check_provider(ModelRoute::Cpu, &folder.path().join("nowhere"))?;
    Ok(())
}

#[test]
fn a_model_of_rows_is_opened_from_what_was_prepared_of_it_and_else_from_the_packages_graph() -> Tested {
    let fixture = embedding()?;
    let parts = row_parts(fixture.package.formula(), &fixture.folder.join("prepared"));
    let context = parts.folder.join("rows").join("context.onnx");
    let graph = fixture.package.files(Device::Gpu).graph;
    let fresh = refusal(prepared_on(runtime()?, &fixture, &parts))?;
    assert!(fresh.starts_with(&format!("the runtime failed: {}: ", graph.display())), "{fresh}");
    fs::create_dir_all(parts.folder.join("rows"))?;
    fs::write(&context, graph::pooled()?)?;
    let kept = refusal(prepared_on(runtime()?, &fixture, &parts))?;
    assert!(kept.starts_with(&format!("the runtime failed: {}: ", context.display())), "{kept}");
    assert_eq!(fs::read(&context)?, graph::pooled()?);
    Ok(())
}
