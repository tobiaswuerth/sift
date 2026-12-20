use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::session::{Breakdown, Choice, Course, Runtime, Session};
use sift_model::package::{Package, Trust};
use sift_model::reference::{Case, Reference};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::runtime::library;
use tempfile::TempDir;

use crate::Tested;
use crate::graph;

const NEAR: f32 = 1e-6;
const OPEN_WAIT: Duration = Duration::from_secs(60);

struct Fixture {
    _root: TempDir,
    folder: PathBuf,
    package: Package,
}

struct Sample {
    row: Vec<u32>,
    output: Vec<f32>,
}

fn runtime() -> Result<Runtime, Box<dyn std::error::Error>> {
    let Some(path) = library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    Ok(Runtime::open(&path)?)
}

fn apart(found: &[f32], wanted: &[f32]) -> f32 {
    found.iter().zip(wanted).map(|(one, other)| (one - other).abs()).fold(0.0, f32::max)
}

fn opened(folder: &Path) -> Result<Package, Box<dyn std::error::Error>> {
    let clock: Arc<Still> = Arc::new(Still::default());
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
    Ok(Package::open(&Disk::from(shared), folder, Trust::Name, deadline)?)
}

fn weights() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let header = "{\"w\":{\"dtype\":\"F32\",\"shape\":[2],\"data_offsets\":[0,8]}}";
    let mut bytes = Vec::new();
    bytes.extend(u64::try_from(header.len())?.to_le_bytes());
    bytes.extend(header.as_bytes());
    bytes.extend([0_u8; 8]);
    Ok(bytes)
}

fn placed(graph: &[u8], recipe: &str, reference: &[u8]) -> Result<Fixture, Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join("a".repeat(64));
    let weights = weights()?;
    std::fs::create_dir_all(folder.join("graphs.gpu"))?;
    std::fs::create_dir_all(folder.join("graphs.cpu"))?;
    std::fs::write(folder.join("package.json"), recipe)?;
    std::fs::write(folder.join("tokenizer.json"), sift_testkit::tiny::tokenizer())?;
    std::fs::write(folder.join("reference.bin"), reference)?;
    std::fs::write(folder.join("graphs.gpu/model.onnx"), graph)?;
    std::fs::write(folder.join("graphs.gpu/weights.safetensors"), &weights)?;
    std::fs::write(folder.join("graphs.cpu/model.onnx"), graph)?;
    std::fs::write(folder.join("graphs.cpu/weights.safetensors"), &weights)?;
    let package = opened(&folder)?;
    Ok(Fixture { _root: root, folder, package })
}

fn recipe(kind: &str, width: usize, output: &str, cosine: f64) -> String {
    let most = graph::WORDS;
    format!(
        concat!(
            r#"{{"kind":"{kind}","width":{width},"most_tokens":{most},"query":"query: ","#,
            r#""passage":"passage: ","inputs":["input_ids","attention_mask"],"output":"{output}","#,
            r#""files":{{"tokenizer":"tokenizer.json","reference":"reference.bin","#,
            r#""gpu":{{"graph":"graphs.gpu/model.onnx","weights":"graphs.gpu/weights.safetensors"}},"#,
            r#""cpu":{{"graph":"graphs.cpu/model.onnx","weights":"graphs.cpu/weights.safetensors"}}}},"#,
            r#""cosine":{cosine:.4}}}"#
        ),
        kind = kind,
        width = width,
        most = most,
        output = output,
        cosine = cosine
    )
}

fn reference(width: u32, samples: Vec<Sample>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let cases = samples.into_iter().map(|sample| Case { ids: sample.row, output: sample.output });
    Ok(Reference::new(width, cases.collect::<Vec<Case>>())?.bytes())
}

fn sample_rows() -> Vec<Vec<u32>> {
    vec![vec![1, 2, 3], vec![7], vec![0, 4, 5, 6, 2]]
}

fn embedding_reference(rows: &[Vec<u32>]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut samples = Vec::new();
    for row in rows {
        samples.push(Sample { row: row.clone(), output: graph::expected(row)? });
    }
    reference(u32::try_from(graph::WIDTH)?, samples)
}

fn embedding() -> Result<Fixture, Box<dyn std::error::Error>> {
    let reference = embedding_reference(&sample_rows())?;
    placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 0.99), &reference)
}

fn ranking() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut samples = Vec::new();
    for row in sample_rows() {
        let output = vec![graph::expected_score(&row)?];
        samples.push(Sample { row, output });
    }
    let reference = reference(1, samples)?;
    placed(&graph::scored()?, &recipe("ranking", 1, "scores", 0.99), &reference)
}

fn poisoned() -> Result<Fixture, Box<dyn std::error::Error>> {
    let sample = Sample { row: vec![1, 2, 3], output: vec![0.0; graph::WIDTH] };
    let reference = reference(u32::try_from(graph::WIDTH)?, vec![sample])?;
    placed(&graph::poisoned()?, &recipe("embedding", graph::WIDTH, "poisoned", 0.99), &reference)
}

fn mismatched() -> Result<Fixture, Box<dyn std::error::Error>> {
    let row = vec![1, 2, 3];
    let output = graph::expected(&row)?.into_iter().map(|value| -value).collect();
    let reference = reference(u32::try_from(graph::WIDTH)?, vec![Sample { row, output }])?;
    placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 0.99), &reference)
}

fn context_at(fixture: &Fixture, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let at = fixture.folder.join("engines").join(name);
    std::fs::create_dir_all(&at)?;
    let path = at.join("context.onnx");
    std::fs::write(&path, graph::pooled()?)?;
    std::fs::write(at.join("engine.plan"), b"a plan beside its context")?;
    Ok(path)
}

fn refusal(result: Result<Session, Breakdown>) -> Result<String, Box<dyn std::error::Error>> {
    match result {
        Err(breakdown) => Ok(breakdown.to_string()),
        Ok(_) => Err("the session was opened".into()),
    }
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
    let fixture = embedding()?;
    let mut session = runtime()?.staffed(2).session(&fixture.package, Choice::Auto)?;
    assert_eq!(session.course(), Course::Cpu);
    assert_eq!(session.to_string(), "cpu");
    let rows = sample_rows();
    let found = session.embed(&rows)?;
    assert_eq!(found.len(), rows.len());
    for (place, (vector, row)) in found.iter().zip(&rows).enumerate() {
        let wanted = graph::expected(row)?;
        let gap = apart(vector, &wanted);
        assert!(gap < NEAR, "row {place} of {} tokens differs by {gap}", row.len());
    }
    Ok(())
}

#[test]
fn padding_a_row_to_the_longest_of_its_batch_changes_nothing() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.session(&fixture.package, Choice::Cpu)?;
    let alone = session.embed(&[vec![1, 2]])?;
    let beside = session.embed(&[vec![1, 2], vec![3, 4, 5, 6, 7]])?;
    let Some(first) = beside.first() else { return Err("the batch answered no vector".into()) };
    assert_eq!(alone.len(), 1);
    let Some(single) = alone.first() else { return Err("the single row answered no vector".into()) };
    let gap = apart(single, first);
    assert!(gap < NEAR, "the padded batch changed the first vector by {gap}");
    Ok(())
}

#[test]
fn an_empty_batch_is_answered_and_a_row_of_most_tokens_works() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.session(&fixture.package, Choice::Cpu)?;
    assert_eq!(session.embed(&[])?, Vec::<Vec<f32>>::new());
    assert_eq!(session.score(&[])?, Vec::<f32>::new());
    let row = vec![1_u32, 2, 3, 4, 5, 6, 7, 0];
    assert_eq!(row.len(), graph::WORDS);
    let found = session.embed(std::slice::from_ref(&row))?;
    let Some(vector) = found.first() else { return Err("the row answered no vector".into()) };
    let gap = apart(vector, &graph::expected(&row)?);
    assert!(gap < NEAR, "the row of most_tokens differs by {gap}");
    let refused = session.embed(&[vec![1_u32; graph::WORDS.saturating_add(1)]]).err();
    let said = refused.map(|error| error.to_string());
    assert_eq!(said.as_deref(), Some("a row holds 9 tokens, more than the recipe's 8: cut it to most_tokens"));
    Ok(())
}

#[test]
fn an_empty_row_is_refused_for_embedding_and_scoring() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.session(&fixture.package, Choice::Cpu)?;
    let refused = session.embed(&[vec![1], Vec::new()]).err().map(|error| error.to_string());
    assert_eq!(refused.as_deref(), Some("a row holds no token: every row needs at least one"));
    let scored = session.score(&[Vec::new()]).err().map(|error| error.to_string());
    assert_eq!(scored.as_deref(), Some("a row holds no token: every row needs at least one"));
    Ok(())
}

#[test]
fn a_package_whose_reference_does_not_match_is_refused_with_the_cosine_found() -> Tested {
    let fixture = mismatched()?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Cpu))?;
    assert_eq!(
        said,
        "no route could run the package: cpu: the reference check found cosine -1.0000, below the required 0.9900"
    );
    Ok(())
}

#[test]
fn a_value_that_is_not_a_number_refuses_the_route() -> Tested {
    let fixture = poisoned()?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Cpu))?;
    assert_eq!(said, "no route could run the package: cpu: the graph answered a value that is not a number");
    Ok(())
}

#[test]
fn device_gpu_on_a_cpu_only_library_names_each_route_tried_and_why() -> Tested {
    let fixture = embedding()?;
    let time = std::fs::metadata(fixture.folder.join("package.json"))?.modified()?;
    let late = time.checked_add(Duration::from_secs(60)).ok_or("a later time")?;
    let first = context_at(&fixture, "first-context")?;
    let second = context_at(&fixture, "second-context")?;
    std::fs::File::options().write(true).open(&first)?.set_modified(time)?;
    std::fs::File::options().write(true).open(&second)?.set_modified(late)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Gpu))?;
    assert!(said.starts_with("no route could run the package: context: every engine context under "), "{said}");
    let second_at = said.find("second-context").ok_or("the newer context is not named")?;
    let first_at = said.find("first-context").ok_or("the older context is not named")?;
    assert!(second_at < first_at, "{said}");
    assert!(said.contains("rtx: the runtime failed: "), "{said}");
    assert!(said.contains("onnxruntime_providers_nv_tensorrt_rtx"), "{said}");
    assert!(!said.contains("cpu:"), "{said}");
    Ok(())
}

#[test]
fn an_rtx_context_is_opened_without_writing_options() -> Tested {
    let fixture = embedding()?;
    let folder = fixture.folder.join("engines").join("rtx");
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("context.onnx"), graph::pooled()?)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Gpu))?;
    assert!(said.contains("rtx: the runtime failed: "), "{said}");
    Ok(())
}

#[test]
fn an_engines_path_that_is_not_a_folder_is_reported() -> Tested {
    let fixture = embedding()?;
    std::fs::write(fixture.folder.join("engines"), b"not a folder")?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Gpu))?;
    assert!(said.contains("context: the runtime failed: the folder "), "{said}");
    assert!(said.contains("cannot be read: "), "{said}");
    Ok(())
}

#[test]
fn a_ranking_graph_answers_one_score_a_row() -> Tested {
    let fixture = ranking()?;
    let mut session = runtime()?.session(&fixture.package, Choice::Cpu)?;
    let rows = sample_rows();
    let found = session.score(&rows)?;
    assert_eq!(found.len(), rows.len());
    for (place, (score, row)) in found.iter().zip(&rows).enumerate() {
        let wanted = graph::expected_score(row)?;
        let gap = (score - wanted).abs();
        assert!(gap < NEAR, "row {place} scored {score}, the arithmetic gives {wanted}");
    }
    Ok(())
}

#[test]
fn a_score_needs_a_graph_of_one_value_a_row() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.session(&fixture.package, Choice::Cpu)?;
    let refused = session.score(&sample_rows()).err().map(|error| error.to_string());
    assert_eq!(
        refused.as_deref(),
        Some("the graph answered a shape sift cannot read: one score a row needs width 1, the graph answers 4")
    );
    Ok(())
}

#[test]
fn a_graph_missing_the_recipes_output_is_refused_with_its_name() -> Tested {
    let reference = embedding_reference(&sample_rows())?;
    let fixture = placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "absent", 0.99), &reference)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Cpu))?;
    assert!(said.contains("no output absent"), "{said}");
    Ok(())
}

#[test]
fn a_reference_of_another_width_is_refused() -> Tested {
    let wide = graph::WIDTH.saturating_add(1);
    let sample = Sample { row: vec![1, 2, 3], output: vec![0.5; wide] };
    let reference = reference(u32::try_from(wide)?, vec![sample])?;
    let fixture = placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 0.99), &reference)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Cpu))?;
    assert!(said.contains("the reference holds 5 values but the graph answered 4"), "{said}");
    Ok(())
}

#[test]
fn a_graph_of_another_shape_is_refused() -> Tested {
    let engine = runtime()?;
    let reference = embedding_reference(&sample_rows())?;
    let flat = placed(&graph::flat()?, &recipe("embedding", graph::WIDTH, "flat", 0.99), &reference)?;
    let said = refusal(engine.session(&flat.package, Choice::Cpu))?;
    assert!(said.contains("the graph answered a shape sift cannot read: ["), "{said}");
    let bent = placed(&graph::bent()?, &recipe("embedding", graph::WIDTH, "bent", 0.99), &reference)?;
    let refused = refusal(engine.session(&bent.package, Choice::Cpu))?;
    assert!(refused.contains("the graph answered a shape sift cannot read: ["), "{refused}");
    Ok(())
}

#[test]
fn engine_contexts_beyond_the_walk_depth_are_not_used() -> Tested {
    let fixture = embedding()?;
    let mut at = fixture.folder.join("engines");
    for place in 0..4 {
        at = at.join(format!("level{place}"));
    }
    std::fs::create_dir_all(&at)?;
    std::fs::write(at.join("context.onnx"), graph::pooled()?)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Gpu))?;
    assert!(said.starts_with("no route could run the package: context: no engine context lies under "), "{said}");
    Ok(())
}

#[test]
fn a_graph_the_runtime_cannot_read_refuses_the_route() -> Tested {
    let reference = embedding_reference(&sample_rows())?;
    let fixture = placed(b"not an onnx graph", &recipe("embedding", graph::WIDTH, "vectors", 0.99), &reference)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Cpu))?;
    assert!(said.starts_with("no route could run the package: cpu: the runtime failed: "), "{said}");
    Ok(())
}

#[test]
fn a_token_beyond_the_table_is_refused_by_the_runtime() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.session(&fixture.package, Choice::Cpu)?;
    let said = session.embed(&[vec![99]]).err().map(|error| error.to_string());
    let refused = said.ok_or("a token beyond the table was accepted")?;
    assert!(refused.starts_with("the runtime failed: "), "{refused}");
    Ok(())
}

#[test]
fn a_graph_that_answers_whole_numbers_is_refused() -> Tested {
    let reference = embedding_reference(&sample_rows())?;
    let fixture = placed(&graph::whole()?, &recipe("embedding", graph::WIDTH, "whole", 0.99), &reference)?;
    let said = refusal(runtime()?.session(&fixture.package, Choice::Cpu))?;
    assert!(said.contains("the runtime failed: "), "{said}");
    Ok(())
}
