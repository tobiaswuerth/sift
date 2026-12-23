use std::path::PathBuf;
use std::process::Command;

use sift_infer::session::Choice;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel, write};

use crate::Tested;
use crate::golden;
use crate::rig::{
    EMBEDDERS, GOLDEN_NEAR, MISSING, POOLINGS, RANK_POOLINGS, apart, embedding_rows, model, packed, packed_open,
    reencoded, retyped, runtime_folder, stripped, width_refusal, with_unused_row,
};
use crate::weights::Half;

const COMPRESSED_NEAR: f32 = 0.05;

#[test]
fn the_packed_graph_equals_the_recorded_golden_vectors_for_every_embedding_model() -> Tested {
    for kind in EMBEDDERS {
        for pooled in POOLINGS {
            let cache = packed(kind, pooled)?;
            let found = cache.loaded.embed(&[golden::ROW.to_vec()])?;
            let wanted = golden::expected(kind, pooled)?;
            let inside = found.get(..wanted.len()).ok_or("the golden length")?;
            let gap = apart(inside, &wanted);
            assert!(gap < GOLDEN_NEAR, "{kind:?} {pooled:?}: differing by {gap}");
        }
    }
    Ok(())
}

#[test]
fn the_packed_graph_equals_the_recorded_golden_score_for_the_ranking_model() -> Tested {
    for pooled in RANK_POOLINGS {
        let cache = packed(TinyModel::Ranker, pooled)?;
        let found = cache.loaded.score(&[golden::ROW.to_vec()])?;
        let wanted = golden::expected(TinyModel::Ranker, pooled)?;
        assert_eq!(found.len(), wanted.len());
        let gap = apart(&found, &wanted);
        assert!(gap < GOLDEN_NEAR, "{pooled:?}: differing by {gap}");
    }
    Ok(())
}

#[test]
fn a_published_folder_with_a_missing_weight_is_refused_with_its_name() -> Tested {
    let runtime = sift_testkit::runtime::shared()?;
    for case in MISSING {
        let folder = stripped(case.kind, case.pooled, case.tensor)?;
        let to = tempfile::tempdir()?;
        let said =
            sift_infer::pack::pack(folder.path(), to.path(), case.width, runtime).err().map(|fault| fault.to_string());
        let expected = format!("the weights lack the tensor `{}`", case.tensor);
        assert_eq!(said.as_deref(), Some(expected.as_str()), "{:?}", case.kind);
    }
    Ok(())
}

#[test]
fn the_packed_graph_equals_the_golden_vectors_for_compressed_weight_files() -> Tested {
    for half in [Half::Bf16, Half::F16] {
        let source = reencoded(TinyModel::ModernBert, Pooled::Mean, half)?;
        let (published, loaded) = crate::rig::load(source.path())?;
        let found = loaded.embed(&[golden::ROW.to_vec()])?;
        let wanted = golden::expected(TinyModel::ModernBert, Pooled::Mean)?;
        let inside = found.get(..wanted.len()).ok_or("the golden length")?;
        let gap = apart(inside, &wanted);
        assert!(gap < COMPRESSED_NEAR, "{half:?}: differing by {gap}, width {}", published.formula().width);
    }
    Ok(())
}

#[test]
fn a_ranker_without_a_classifier_bias_packs_and_matches() -> Tested {
    let folder = stripped(TinyModel::Ranker, Pooled::Mean, "classifier.bias")?;
    let (_published, loaded) = crate::rig::load(folder.path())?;
    let found = loaded.score(&[golden::ROW.to_vec()])?;
    let gap = (found.first().copied().unwrap_or_default() - golden::BIASLESS_RANKER).abs();
    assert!(gap < GOLDEN_NEAR, "differing by {gap}");
    Ok(())
}

#[test]
fn the_same_published_folder_always_gives_the_same_package_hash() -> Tested {
    let (source, package, _loaded) = model(TinyModel::ModernBert, Pooled::Mean)?;
    let runtime = sift_testkit::runtime::shared()?;
    let width = package.formula().width;
    let first_output = tempfile::tempdir()?;
    let second_output = tempfile::tempdir()?;
    let first = sift_infer::pack::pack(source.path(), first_output.path(), width, runtime)?;
    let second = sift_infer::pack::pack(source.path(), second_output.path(), width, runtime)?;
    let first_name = first.path.file_name().and_then(|name| name.to_str()).ok_or("a name")?.to_owned();
    let second_name = second.path.file_name().and_then(|name| name.to_str()).ok_or("a name")?.to_owned();
    assert_eq!(first_name.len(), 64);
    assert_eq!(first_name, second_name);
    assert!(first_name.chars().all(|letter| letter.is_ascii_hexdigit()));
    let stored = packed_open(&first.path)?;
    assert_eq!(stored.name().to_string(), first_name);
    let again = sift_infer::pack::pack(source.path(), first_output.path(), width, runtime)?;
    assert_eq!(again.path, first.path);
    Ok(())
}

#[test]
fn a_width_the_model_cannot_keep_is_refused() -> Tested {
    assert_eq!(
        width_refusal(TinyModel::Ranker, Pooled::Mean, 2)?,
        "a package of this model keeps between 1 and 1 dimensions, not 2"
    );
    assert_eq!(
        width_refusal(TinyModel::ModernBert, Pooled::Mean, 17)?,
        "a package of this model keeps between 1 and 16 dimensions, not 17"
    );
    assert_eq!(
        width_refusal(TinyModel::Qwen3Wide, Pooled::Last, 2049)?,
        "a package of this model keeps between 1 and 1024 dimensions, not 2049"
    );
    assert_eq!(
        width_refusal(TinyModel::Bert, Pooled::First, 0)?,
        "a package of this model keeps between 1 and 16 dimensions, not 0"
    );
    Ok(())
}

#[test]
fn a_weight_of_another_kind_is_refused_with_its_name() -> Tested {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::ModernBert, Pooled::Mean)?;
    retyped(folder.path(), br#""dtype":"F32""#, br#""dtype":"I32""#)?;
    let runtime = sift_testkit::runtime::shared()?;
    let to = tempfile::tempdir()?;
    let said = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).err().map(|fault| fault.to_string());
    let expected = "the weight `embeddings.norm.weight` is stored as I32, which a 32-bit package cannot hold";
    assert_eq!(said.as_deref(), Some(expected));
    Ok(())
}

#[test]
fn prompts_with_escapes_are_written_into_the_recipe() -> Tested {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::ModernBert, Pooled::Mean)?;
    let written = r#"{"prompts":{"query":"say \"hi\" \\ path\r\nline\ttab\u0001","document":""}}"#;
    std::fs::write(folder.path().join("config_sentence_transformers.json"), written)?;
    let runtime = sift_testkit::runtime::shared()?;
    let to = tempfile::tempdir()?;
    let result = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime)?;
    let package = packed_open(&result.path)?;
    assert_eq!(package.formula().query, "say \"hi\" \\ path\r\nline\ttab\u{1}");
    Ok(())
}

#[test]
fn half_edge_values_in_an_unused_row_convert() -> Tested {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Bert, Pooled::Mean)?;
    with_unused_row(folder.path(), &[1.0e-8, 2.5e-6, 0.0, -0.0], Some(Half::F16))?;
    let runtime = sift_testkit::runtime::shared()?;
    let to = tempfile::tempdir()?;
    let result = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime)?;
    let package = packed_open(&result.path)?;
    assert_eq!(package.reference().width(), 16);
    Ok(())
}

#[test]
fn weights_that_are_no_numbers_refuse_a_model_even_in_an_unused_row() -> Tested {
    let runtime = sift_testkit::runtime::shared()?;
    for half in [None, Some(Half::F16), Some(Half::Bf16)] {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let folder = tempfile::tempdir()?;
            write(folder.path(), TinyModel::Bert, Pooled::Mean)?;
            with_unused_row(folder.path(), &[1.0, value], half)?;
            let to = tempfile::tempdir()?;
            let refused = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).err();
            let said = "the weight `embeddings.word_embeddings.weight` holds a value that is no finite number: the \
                        published files are damaged or unfinished, so fetch them again or choose another model";
            assert_eq!(refused.map(|fault| fault.to_string()).as_deref(), Some(said), "{value} as {half:?}");
        }
    }
    Ok(())
}

#[test]
fn a_position_table_shorter_than_the_longest_text_is_refused() -> Tested {
    let runtime = sift_testkit::runtime::shared()?;
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Bert, Pooled::Mean)?;
    let path = folder.path().join("config.json");
    let text = std::fs::read_to_string(&path)?;
    std::fs::write(&path, text.replace("\"max_position_embeddings\": 40", "\"max_position_embeddings\": 41"))?;
    let to = tempfile::tempdir()?;
    let refused = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).err().ok_or("a short table")?;
    assert_eq!(refused.to_string(), "the position table holds 40 rows, where the longest text needs 41");
    Ok(())
}

#[test]
fn an_epsilon_too_small_for_sixteen_bits_is_refused() -> Tested {
    let runtime = sift_testkit::runtime::shared()?;
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Qwen3, Pooled::Last)?;
    let path = folder.path().join("config.json");
    let text = std::fs::read_to_string(&path)?;
    let to = tempfile::tempdir()?;
    std::fs::write(&path, text.replace("\"rms_norm_eps\": 1e-6", "\"rms_norm_eps\": 9.6e-7"))?;
    assert_eq!(sift_infer::pack::pack(folder.path(), to.path(), 16, runtime)?.verdict, "passed");
    std::fs::write(&path, text.replace("\"rms_norm_eps\": 1e-6", "\"rms_norm_eps\": 9.4e-7"))?;
    let refused = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).err().ok_or("a tiny epsilon")?;
    assert_eq!(refused.to_string(), "the tensor `the norm's epsilon` holds a value too large for a 16-bit float");
    Ok(())
}

#[test]
fn folders_that_cannot_be_used_are_refused() -> Tested {
    let runtime = sift_testkit::runtime::shared()?;
    let empty = tempfile::tempdir()?;
    let to = tempfile::tempdir()?;
    let said = sift_infer::pack::pack(empty.path(), to.path(), 16, runtime).err().map(|fault| fault.to_string());
    let Some(said) = said else { return Err("the empty folder was packed".into()) };
    assert!(said.ends_with("config.json is missing"), "{said}");
    let (source, published, _loaded) = model(TinyModel::ModernBert, Pooled::Mean)?;
    let weights = source.path().join("model.safetensors");
    std::fs::remove_file(&weights)?;
    let missing = sift_infer::pack::pack(source.path(), to.path(), published.formula().width, runtime)
        .err()
        .map(|fault| fault.to_string());
    let Some(missing) = missing else { return Err("the weights-free folder was packed".into()) };
    assert!(missing.ends_with("model.safetensors is missing"), "{missing}");
    Ok(())
}

#[test]
fn no_arguments_names_the_package_option_and_the_pack_command() -> Tested {
    let ran = Command::new(env!("CARGO_BIN_EXE_sift-model")).output()?;
    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "sift-model: give --package FOLDER to run a model or the pack subcommand\n"
    );
    Ok(())
}

#[test]
fn the_pack_command_writes_the_package_and_prints_its_path_and_verdict() -> Tested {
    let runtime = runtime_folder()?;
    let source = tempfile::tempdir()?;
    write(source.path(), TinyModel::Bert, Pooled::Mean)?;
    let output = tempfile::tempdir()?;
    let ran = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .arg("--runtime")
        .arg(&runtime)
        .arg("pack")
        .arg("--from")
        .arg(source.path())
        .arg("--to")
        .arg(output.path())
        .arg("--width")
        .arg("16")
        .output()?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(String::from_utf8_lossy(&ran.stderr), "");
    let printed = String::from_utf8_lossy(&ran.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 2);
    let path = PathBuf::from(lines.first().ok_or("the path line")?);
    let named = path.file_name().and_then(|name| name.to_str()).ok_or("a name")?;
    assert_eq!(named.len(), 64);
    assert_eq!(lines.get(1), Some(&"reference check: passed"));
    let package = packed_open(&path)?;
    assert_eq!(package.reference().cases().len(), 26);
    assert_eq!(package.reference().width(), 16);
    Ok(())
}

#[test]
fn pack_faults_show_their_reason_and_cause() {
    use sift_infer::pack::PackFault;
    use sift_model::onnx::Flaw;
    use sift_store::failure::Failure;

    let missing = Failure::Missing(PathBuf::from("model.safetensors"));
    assert_eq!(PackFault::from(missing).to_string(), "model.safetensors is missing");
    assert_eq!(PackFault::WeightExtent("w".to_owned()).to_string(), "the weight `w` is too large to hold in a package");
    let graph = PackFault::Graph { graph: "g".to_owned(), flaw: Flaw::Unmade("out".to_owned()) };
    assert_eq!(
        graph.to_string(),
        "the graph `g` is malformed: the graph's output `out` is provided by no input, tensor or node: name one that is"
    );
    let coded = PackFault::from(Flaw::Unmade("out".to_owned()));
    assert_eq!(
        coded.to_string(),
        "the graph `sift` is malformed: the graph's output `out` is provided by no input, tensor or node: name one that is"
    );
    let ended = PackFault::BuilderFailed { program: "trtexec".to_owned(), code: None };
    assert_eq!(ended.to_string(), "the builder `trtexec` ended without an exit code");
}

#[test]
fn extreme_rope_theta_values_convert_without_infinite_or_nan_tables() -> Tested {
    let runtime = sift_testkit::runtime::shared()?;
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Qwen3, Pooled::Last)?;
    let path = folder.path().join("config.json");
    let text = std::fs::read_to_string(&path)?;
    std::fs::write(&path, text.replace("\"rope_theta\": 10000.0", "\"rope_theta\": 1e308"))?;
    let to = tempfile::tempdir()?;
    let packed = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).map_err(|fault| fault.to_string())?;
    assert_eq!(packed.verdict, "passed");
    std::fs::write(&path, text.replace("\"rope_theta\": 10000.0", "\"rope_theta\": -10000.0"))?;
    let refused = sift_infer::pack::pack(folder.path(), to.path(), 16, runtime).err().ok_or("a negative theta")?;
    assert_eq!(refused.to_string(), "the graph answered a value that is not a number");
    Ok(())
}

#[test]
fn a_session_answers_the_golden_vectors_of_the_packed_models() -> Tested {
    let cache = packed(TinyModel::Qwen3, Pooled::Last)?;
    let mut session = cache.runtime.session(&cache.package, Choice::Cpu)?;
    let found = session.embed(&[golden::ROW.to_vec()])?;
    let flattened: Vec<f32> = found.into_iter().flatten().collect();
    let wanted = golden::expected(TinyModel::Qwen3, Pooled::Last)?;
    assert_eq!(flattened.len(), wanted.len());
    let gap = apart(&flattened, &wanted);
    assert!(gap < GOLDEN_NEAR, "differing by {gap}");
    let mut seeded = Seeded::new(41);
    let rows = embedding_rows(&mut seeded)?;
    assert_eq!(session.embed(&rows)?.len(), rows.len());
    Ok(())
}

#[test]
fn a_session_breakdown_is_shown_as_a_pack_fault() {
    let fault = sift_infer::pack::PackFault::from(sift_infer::session::Breakdown::Library {
        path: PathBuf::from("absent-library.so"),
        cause: "unreadable".to_owned(),
    });
    assert_eq!(fault.to_string(), "the runtime library absent-library.so cannot be loaded: unreadable");
}
