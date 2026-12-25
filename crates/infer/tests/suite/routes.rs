use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_infer::session::check_provider;
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::rung::Rung;
use sift_model::trial::EngineTrial;
use sift_proto::message::Message;
use sift_start::SEARCH_PATH;
use sift_testkit::runtime::library;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::binary::{Ran, hello, ran, reason, run};
use crate::graph;
use crate::rig::{model, model_folder, runtime_folder};
use crate::session::{Fixture, embedding, refusal, runtime};
use crate::spared::alone;

#[cfg(windows)]
const RTX_PROVIDER: &str = "onnxruntime_providers_nv_tensorrt_rtx.dll";
#[cfg(unix)]
const RTX_PROVIDER: &str = "libonnxruntime_providers_nv_tensorrt_rtx.so";
#[cfg(windows)]
pub(crate) const TENSORRT_PROVIDER: &str = "onnxruntime_providers_tensorrt.dll";
#[cfg(unix)]
pub(crate) const TENSORRT_PROVIDER: &str = "libonnxruntime_providers_tensorrt.so";

const GIBIBYTE: u64 = 1 << 30;

pub(crate) fn sized_at(fixture: &Fixture, rows: u32) -> Tested {
    let context = context_at(fixture, &format!("a-gpu/{rows}-rows"))?;
    let tokens = fixture.package.formula().longest_row();
    let record = Rung { rows, tokens }.written();
    Ok(fs::write(context.with_file_name("engine.json"), record)?)
}

pub(crate) fn refusals(said: &str) -> Vec<(u32, bool)> {
    let engines = said.split("-rows").map(|before| before.rsplit(['/', '\\']).next().unwrap_or_default());
    let named = engines.filter_map(|rows| rows.parse().ok());
    let reasons = said.split("-rows").skip(1).map(|after| after.contains("it needs "));
    named.zip(reasons).collect()
}

fn context_at(fixture: &Fixture, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let at = fixture.folder.join("engines").join(name);
    fs::create_dir_all(&at)?;
    let path = at.join("context.onnx");
    fs::write(&path, graph::pooled()?)?;
    fs::write(at.join("engine.plan"), b"a plan beside its context")?;
    fs::write(at.join("engine.json"), br#"{"rows":16,"tokens":65536}"#)?;
    Ok(path)
}

#[test]
fn an_engine_without_a_usable_record_of_its_size_is_refused_with_the_way_out() -> Tested {
    let fixture = embedding()?;
    let context = context_at(&fixture, "a-gpu")?;
    let record = context.with_file_name("engine.json");
    let recorded = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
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
        let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
        let wanted = format!(
            "every engine context under {} was refused: {}: the record beside this engine cannot be used, as it \
             {what}: build the engine again with `sift-model engine`",
            fixture.folder.join("engines").display(),
            Path::new("a-gpu").join("context.onnx").display()
        );
        assert_eq!(said, wanted);
        fs::write(&record, b"again")?;
    }
    fs::write(&record, format!(r#"{{"rows":16,"tokens":{longest}}}"#))?;
    let exact = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(!exact.contains("the record beside this engine"), "{exact}");
    Ok(())
}

#[test]
fn the_tensorrt_route_tries_every_engine_built_for_it_the_newest_first_and_says_why_each_was_refused() -> Tested {
    let fixture = embedding()?;
    let time = fs::metadata(fixture.folder.join("package.json"))?.modified()?;
    let late = time.checked_add(Duration::from_secs(60)).ok_or("a later time")?;
    let first = context_at(&fixture, "first-context")?;
    let second = context_at(&fixture, "second-context")?;
    context_at(&fixture, "rtx")?;
    fs::File::options().write(true).open(&first)?.set_modified(time)?;
    fs::File::options().write(true).open(&second)?.set_modified(late)?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(said.starts_with("every engine context under "), "{said}");
    let second_at = said.find("second-context").ok_or("the newer context is not named")?;
    let first_at = said.find("first-context").ok_or("the older context is not named")?;
    assert!(second_at < first_at, "{said}");
    assert!(!said.contains("rtx"), "{said}");
    Ok(())
}

#[test]
fn the_engine_of_the_usual_size_is_tried_first_and_one_that_does_not_fit_the_free_memory_not_at_all() -> Tested {
    let fixture = embedding()?;
    [4, 32, 64, 16].into_iter().try_for_each(|rows| sized_at(&fixture, rows))?;
    let needs = |rows: u32| Rung { rows, tokens: fixture.package.formula().longest_row() }.needs(Purpose::Embedding);
    let unasked = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert_eq!(refusals(&unasked), [(32, false), (16, false), (4, false), (64, false)], "{unasked}");
    let free = Arc::new(AtomicU64::new(0));
    let told = Arc::clone(&free);
    let asking = runtime()?.roomed(alone(move || Some(told.load(Ordering::SeqCst)).filter(|bytes| *bytes < u64::MAX)));
    let none = refusal(asking.session(&fixture.package, ModelRoute::TensorRt))?;
    let smallest = Rung { rows: 4, tokens: fixture.package.formula().longest_row() }.fits(Purpose::Embedding, 0);
    let cramped = format!(
        "no engine under {} fits this GPU now: of the smallest one, {}",
        fixture.folder.join("engines").display(),
        smallest.err().ok_or("the smallest engine needs memory")?
    );
    assert_eq!((none.as_str(), none.matches(" are free").count()), (cramped.as_str(), 1));
    free.store(needs(16).saturating_add(GIBIBYTE), Ordering::SeqCst);
    let scarce = refusal(asking.session(&fixture.package, ModelRoute::TensorRt))?;
    assert_eq!(refusals(&scarce), [(32, true), (16, false), (4, false), (64, true)], "{scarce}");
    free.store(u64::MAX, Ordering::SeqCst);
    let mute = refusal(asking.session(&fixture.package, ModelRoute::TensorRt))?;
    assert_eq!(refusals(&mute), refusals(&unasked), "{mute}");
    Ok(())
}

#[test]
fn one_engine_is_opened_by_its_name_whatever_memory_is_free() -> Tested {
    let fixture = embedding()?;
    let context = context_at(&fixture, "a-gpu")?;
    let mute = runtime()?.roomed(alone(|| None));
    let refused = mute.session(&fixture.package, ModelRoute::TensorRt).err().ok_or("a refusal")?.to_string();
    let full = runtime()?.roomed(alone(|| Some(0)));
    let named = full.engine(&fixture.package, &context).err().ok_or("no GPU runs this")?.to_string();
    let listed = format!(" was refused: {}: {named}", Path::new("a-gpu").join("context.onnx").display());
    assert!(refused.ends_with(&listed), "{refused} | {named}");
    let gone = full.engine(&fixture.package, Path::new("no-such-engine/context.onnx")).err().ok_or("no engine")?;
    assert!(gone.to_string().contains("the record beside this engine cannot be used, as it is missing"), "{gone}");
    Ok(())
}

#[test]
fn what_an_engine_was_measured_at_counts_for_its_room_and_not_what_was_reckoned() -> Tested {
    let fixture = embedding()?;
    [4, 32, 16].into_iter().try_for_each(|rows| sized_at(&fixture, rows))?;
    let noted = |rows: u32, mebibytes: u32| {
        let trial = EngineTrial { mebibytes, tokens_a_second: 1 };
        fs::write(fixture.folder.join(format!("engines/a-gpu/{rows}-rows/trial.json")), trial.written())
    };
    noted(32, 1_024)?;
    noted(4, 1_025)?;
    let asking = runtime()?.roomed(alone(|| Some(2 * GIBIBYTE)));
    let said = refusal(asking.session(&fixture.package, ModelRoute::TensorRt))?;
    assert_eq!(refusals(&said), [(32, false), (16, true), (4, true)], "{said}");
    fs::write(fixture.folder.join("engines/a-gpu/32-rows/trial.json"), "{}")?;
    let odd = refusal(asking.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(odd.contains("the record beside this engine cannot be used, as it lacks `mebibytes`"), "{odd}");
    Ok(())
}

#[test]
fn the_rtx_route_takes_its_provider_from_the_folder_of_its_libraries_or_from_beside_the_runtime() -> Tested {
    let fixture = embedding()?;
    let beside = library().and_then(|library| Some(library.parent()?.to_owned())).ok_or("the runtime's folder")?;
    let brought = tempfile::tempdir()?;
    let given = runtime()?.provided(brought.path());
    for (runtime, folder) in [(runtime()?, beside.as_path()), (&given, brought.path())] {
        let said = refusal(runtime.session(&fixture.package, ModelRoute::Rtx))?;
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
fn an_rtx_context_is_opened_without_writing_options() -> Tested {
    let fixture = embedding()?;
    let folder = fixture.folder.join("engines").join("rtx");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("context.onnx"), graph::pooled()?)?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::Rtx))?;
    assert!(said.starts_with("the runtime failed: "), "{said}");
    Ok(())
}

#[test]
fn an_engines_path_that_is_not_a_folder_is_reported() -> Tested {
    let fixture = embedding()?;
    fs::write(fixture.folder.join("engines"), b"not a folder")?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(said.starts_with("the runtime failed: the folder "), "{said}");
    assert!(said.contains("cannot be read: "), "{said}");
    Ok(())
}

#[test]
fn engine_contexts_beyond_the_walk_depth_are_not_used() -> Tested {
    let fixture = embedding()?;
    let mut at = fixture.folder.join("engines");
    for place in 0..4 {
        at = at.join(format!("level{place}"));
    }
    fs::create_dir_all(&at)?;
    fs::write(at.join("context.onnx"), graph::pooled()?)?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(said.starts_with("no engine lies under "), "{said}");
    Ok(())
}

#[test]
fn an_engine_context_at_the_deepest_level_of_the_walk_is_tried() -> Tested {
    let fixture = embedding()?;
    context_at(&fixture, "level0/level1/level2")?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(said.starts_with("every engine context under "), "{said}");
    assert!(said.contains("level2"), "{said}");
    Ok(())
}

#[test]
fn engine_contexts_of_one_time_are_tried_in_the_order_of_their_names() -> Tested {
    let fixture = embedding()?;
    let time = fs::metadata(fixture.folder.join("package.json"))?.modified()?;
    let names = ["d-context", "a-context", "c-context", "b-context"];
    for name in names {
        fs::File::options().write(true).open(context_at(&fixture, name)?)?.set_modified(time)?;
    }
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    let mut places = Vec::new();
    for name in ["a-context", "b-context", "c-context", "d-context"] {
        places.push(said.find(name).ok_or("a context that is not named")?);
    }
    assert!(places.is_sorted(), "{said}");
    Ok(())
}

#[test]
fn the_worker_runs_on_the_route_it_is_given_and_on_no_other() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let path = model_folder(&folder, &package);
    for given in [["--device", "cpu"].as_slice(), &[]] {
        let cpu = run(&path, given, &[hello(""), Message::Bye])?;
        assert_eq!(cpu.code, Some(0), "{}", cpu.errors);
        let [Message::Ready(model)] = cpu.messages.as_slice() else { return Err("one model".into()) };
        assert_eq!(model.device, "cpu");
    }
    for route in ["rtx", "tensorrt"] {
        let refused = run(&path, &["--device", route], &[hello("")])?;
        assert_eq!((refused.code, refused.messages.as_slice()), (Some(1), [reason(&refused)].as_slice()));
        assert!(refused.errors.starts_with("sift-model: the runtime library "), "{}", refused.errors);
        assert!(refused.errors.contains("it is not there: `sift setup` brings"), "{}", refused.errors);
    }
    for gone in ["auto", "gpu"] {
        let refused = run(&path, &["--device", gone], &[])?;
        assert_eq!(refused.code, Some(2), "{}", refused.errors);
        assert!(refused.errors.contains("[possible values: tensorrt, rtx, cpu]"), "{}", refused.errors);
    }
    Ok(())
}

fn with_libraries(package: &Path, libraries: &Path, searched: &Path) -> Result<Ran, Box<dyn std::error::Error>> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(package);
    command.args(["--device", "rtx", "--libraries"]).arg(libraries).env(SEARCH_PATH, searched);
    ran(command, &[hello("")])
}

#[test]
fn a_worker_refuses_the_libraries_of_a_folder_that_the_system_does_not_search() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let (path, libraries) = (model_folder(&folder, &package), tempfile::tempdir()?);
    let unsought = with_libraries(&path, libraries.path(), folder.path())?;
    let wanted = format!(
        "sift-model: the system does not search {} for libraries: put it into {SEARCH_PATH} first",
        libraries.path().display()
    );
    assert_eq!((unsought.code, unsought.errors.trim_end()), (Some(1), wanted.as_str()));
    let absent = with_libraries(&path, libraries.path(), libraries.path())?;
    let named = format!("sift-model: the runtime library {}", libraries.path().display());
    assert!(absent.errors.starts_with(&named) && absent.errors.contains("it is not there"), "{}", absent.errors);
    Ok(())
}

#[test]
fn libraries_that_bring_a_runtime_of_their_own_are_run_by_it() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let libraries = tempfile::tempdir()?;
    let runtime = library().ok_or("a runtime")?;
    for name in [runtime.file_name().ok_or("the runtime's name")?, OsStr::new(RTX_PROVIDER)] {
        fs::write(libraries.path().join(name), b"no library")?;
    }
    let ran = with_libraries(&model_folder(&folder, &package), libraries.path(), libraries.path())?;
    let brought = libraries.path().join(runtime.file_name().ok_or("the runtime's name")?);
    let wanted = format!("sift-model: the runtime library {} cannot be loaded: ", brought.display());
    assert!(ran.errors.starts_with(&wanted) && !ran.errors.contains("it is not there"), "{}", ran.errors);
    Ok(())
}

#[test]
fn a_package_that_never_had_an_engine_is_told_so() -> Tested {
    let fixture = embedding()?;
    assert!(!fixture.folder.join("engines").exists());
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    let engines = fixture.folder.join("engines");
    assert_eq!(
        said,
        format!(
            "no engine lies under {}: `sift reader FOLDER` builds the engines of a reading folder, `sift-model engine` that of one package",
            engines.display()
        )
    );
    Ok(())
}

#[test]
fn the_folders_other_programs_write_beside_the_engines_are_not_searched() -> Tested {
    let fixture = embedding()?;
    for name in [".building/0", "rtx"] {
        context_at(&fixture, name)?;
    }
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(said.starts_with("no engine lies under "), "{said}");
    context_at(&fixture, "a-gpu/rtx")?;
    let tried = refusal(runtime()?.session(&fixture.package, ModelRoute::TensorRt))?;
    assert!(tried.starts_with("every engine context under "), "{tried}");
    Ok(())
}

#[test]
fn the_plugin_is_taken_from_the_folder_of_the_libraries_where_only_that_holds_it() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let libraries = tempfile::tempdir()?;
    let plugin = libraries.path().join(RTX_PROVIDER);
    fs::write(&plugin, b"no library")?;
    let ran = with_libraries(&model_folder(&folder, &package), libraries.path(), libraries.path())?;
    assert!(ran.errors.starts_with("sift-model: the runtime failed: "), "{}", ran.errors);
    assert!(ran.errors.contains(&plugin.display().to_string()), "{}", ran.errors);
    Ok(())
}

#[test]
fn a_worker_told_no_folder_takes_the_runtime_from_beside_its_own_program() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let own = tempfile::tempdir()?;
    let program = own.path().join(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_sift-model"), &program)?;
    let mut command = Command::new(program);
    command.arg("--package").arg(model_folder(&folder, &package));
    let ran = ran(command, &[hello("")])?;
    let library = own.path().join(library().ok_or("a runtime")?.file_name().ok_or("the runtime's name")?);
    let wanted = format!("sift-model: the runtime library {} cannot be loaded: ", library.display());
    assert!(ran.errors.starts_with(&wanted), "{}", ran.errors);
    Ok(())
}
