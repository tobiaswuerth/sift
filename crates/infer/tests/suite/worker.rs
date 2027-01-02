use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::page::DecoderTask;
use sift_core::time::{Clock, Deadline};
use sift_infer::work::held::MOST_MODELS_HELD;
use sift_model::engines::{prepared_engines, prepared_place};
use sift_model::package::Package;
use sift_proto::calls::{AnswerWork, CallWork, CropAsked, ModelAnswer};
use sift_proto::lengths::RowLengths;
use sift_proto::page::Picture;
use sift_proto::worker::{ModelFacts, ModelForm, ModelKind, PictureWindow, VERSION, WorkerNews, WorkerOrder};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::homes;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{TinyModel, write};
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::graph;
use crate::layout_package::layout_bench;
use crate::line_package::lines_bench;
use crate::reading_decoder::bench;
use crate::rig::{WIDTH, apart, model, model_folder, row};
use crate::routes::{RTX_PROVIDER, TENSORRT_PROVIDER};
use crate::session::{Sample, embedding_reference, placed, recipe, reference};
use crate::talk::{HELD, Talk, called, graph_form, greeted, hello, loading, program};

const NOT_HELD: &str = "the worker does not hold that model";
const ROWS: u32 = 64;
const PAIRS: u32 = 100;

fn refused(call: u64, reason: &str) -> WorkerNews {
    WorkerNews::Refused { call, reason: reason.to_owned() }
}

fn doubled_from_a_kibi(most: u64) -> Vec<u64> {
    let kibi = 1_u64 << 10;
    std::iter::successors(Some(kibi), |area| area.checked_mul(2)).take_while(|area| *area <= most.max(kibi)).collect()
}

fn rows_facts(package: &Package, rows: u32) -> ModelFacts {
    let formula = package.formula();
    let longest = formula.longest_row();
    ModelFacts {
        package: package.name(),
        width: formula.width,
        lengths: RowLengths::every(longest),
        most_rows: rows,
        sizes: doubled_from_a_kibi(u64::from(rows).saturating_mul(u64::from(longest))),
        window: PictureWindow::default(),
        apart: false,
    }
}

pub(crate) const BYTES_AHEAD: u64 = 192 << 20;

fn page_facts(package: sift_core::hash::ContentHash, sizes: &[u64]) -> ModelFacts {
    let most_rows = sizes.last().copied().and_then(|most| u32::try_from(most).ok()).unwrap_or(1);
    let (lengths, window) = (RowLengths::every(0), PictureWindow::default());
    ModelFacts { package, width: 0, lengths, most_rows, sizes: sizes.to_vec(), window, apart: false }
}

#[test]
fn a_greeting_of_this_version_is_answered_and_one_of_another_is_refused_and_the_worker_goes_on() -> Tested {
    let mut talk = Talk::begun()?;
    let other = "the agent speaks another version of the protocol: both come from one release of sift".to_owned();
    let wrong = talk.asked(&WorkerOrder::Hello { version: VERSION + 1 })?;
    assert_eq!(wrong, WorkerNews::Failed { call: 0, model: 0, reason: other });
    assert_eq!(talk.asked(&hello())?, WorkerNews::Greeted { version: VERSION });
    Ok(())
}

#[test]
fn a_goodbye_and_the_end_of_the_input_end_the_worker_in_silence() -> Tested {
    let mut said_bye = greeted()?;
    said_bye.tell(&WorkerOrder::Bye)?;
    let ended = said_bye.finish()?;
    assert_eq!((ended.code, ended.errors.as_str(), ended.news), (Some(0), "", Vec::new()));
    let closed = greeted()?.finish()?;
    assert_eq!((closed.code, closed.errors.as_str(), closed.news), (Some(0), "", Vec::new()));
    Ok(())
}

#[test]
fn a_caller_that_hangs_up_mid_message_ends_the_worker_with_an_error() -> Tested {
    let mut talk = greeted()?;
    let mut wire = Vec::new();
    sift_proto::stream::send(&mut wire, &hello())?;
    wire.truncate(wire.len() - 1);
    talk.write(&wire)?;
    let ended = talk.finish()?;
    assert_eq!((ended.code, ended.errors.as_str()), (Some(1), "sift-model: a message was cut off\n"));
    Ok(())
}

#[test]
fn an_embedding_model_is_loaded_encodes_and_answers_an_empty_call_with_none() -> Tested {
    for kind in [TinyModel::Qwen3, TinyModel::Qwen3Wide] {
        let (folder, package, mut loaded) = model(kind)?;
        let mut talk = greeted()?;
        let facts = talk.loaded(HELD, ModelKind::Embedding, &model_folder(&folder, &package))?;
        assert_eq!(facts, rows_facts(&package, ROWS));
        let rows = vec![row(&mut Seeded::new(12), 5)?, row(&mut Seeded::new(13), 2)?];
        let AnswerWork::Vectors { width, values } = talk.answered(8, HELD, CallWork::Encode { rows: rows.clone() })?
        else {
            return Err("vectors".into());
        };
        assert_eq!(width, package.formula().width);
        assert_eq!(values.len(), rows.len() * usize::try_from(width)?);
        assert!(apart(&values, &loaded.embed(&rows)?) < 1e-5);
        let none = talk.answered(9, HELD, CallWork::Encode { rows: Vec::new() })?;
        assert_eq!(none, AnswerWork::Vectors { width, values: Vec::new() });
    }
    let (folder, package, _loaded) = model(TinyModel::ModernBert)?;
    let mut talk = greeted()?;
    let facts = talk.loaded(HELD, ModelKind::Embedding, &model_folder(&folder, &package))?;
    assert_eq!(usize::try_from(facts.width)?, WIDTH);
    Ok(())
}

#[test]
fn a_ranking_model_is_loaded_ranks_and_answers_an_empty_call_with_none() -> Tested {
    let (folder, package, mut loaded) = model(TinyModel::Ranker)?;
    let mut talk = greeted()?;
    let facts = talk.loaded(HELD, ModelKind::Ranking, &model_folder(&folder, &package))?;
    assert_eq!(facts, rows_facts(&package, PAIRS));
    let pairs = vec![row(&mut Seeded::new(21), 4)?, row(&mut Seeded::new(22), 6)?];
    let AnswerWork::Scores { values } = talk.answered(2, HELD, CallWork::Rank { pairs: pairs.clone() })? else {
        return Err("scores".into());
    };
    assert!(apart(&values, &loaded.score(&pairs)?) < 1e-5);
    let none = talk.answered(3, HELD, CallWork::Rank { pairs: Vec::new() })?;
    assert_eq!(none, AnswerWork::Scores { values: Vec::new() });
    Ok(())
}

#[test]
fn every_kind_of_page_model_is_loaded_and_says_what_it_admits_and_takes_ahead() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let (lines, reading, describing) = (lines_bench()?, bench()?, describer_bench()?);
    let mut talk = greeted()?;
    let facts = talk.loaded(1, ModelKind::Layout, &layout.folder())?;
    let ahead =
        |calls: u32, told: ModelFacts| ModelFacts { window: PictureWindow { calls, bytes: BYTES_AHEAD }, ..told };
    assert_eq!(facts, ahead(2, page_facts(layout.package.name(), &[1])));
    let lettering = talk.loaded(2, ModelKind::Lines, &lines.folder())?;
    assert_eq!(lettering, page_facts(lines.package.name(), &[1]));
    let WorkerNews::Loaded { model: 3, facts: seated, .. } =
        talk.asked(&loading(3, ModelKind::Reading, &reading.folder(), graph_form(), 3))?
    else {
        return Err("a reading model".into());
    };
    assert_eq!(seated, ahead(6, page_facts(reading.package.name(), &[3])));
    let described = talk.loaded(4, ModelKind::Describing, &describing.folder())?;
    assert_eq!(described, ahead(2, page_facts(describing.package.name(), &[1])));
    Ok(())
}

#[test]
fn an_unloaded_model_is_no_longer_held_and_one_never_held_is_unloaded_all_the_same() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Embedding, &model_folder(&folder, &package))?;
    assert_eq!(talk.asked(&WorkerOrder::Unload { model: HELD })?, WorkerNews::Unloaded { model: HELD });
    let rows = vec![vec![1, 2]];
    assert_eq!(talk.call(4, HELD, CallWork::Encode { rows })?, refused(4, NOT_HELD));
    assert_eq!(talk.asked(&WorkerOrder::Unload { model: 7 })?, WorkerNews::Unloaded { model: 7 });
    Ok(())
}

fn crop() -> Result<Picture, Box<dyn std::error::Error>> {
    Ok(Picture::new(16, 16, vec![7; 16 * 16 * 3])?)
}

#[test]
fn a_call_or_a_turn_for_a_model_that_is_not_held_is_refused_and_the_worker_goes_on() -> Tested {
    let mut talk = greeted()?;
    let rows = vec![vec![1, 2]];
    assert_eq!(talk.call(1, 9, CallWork::Encode { rows: rows.clone() })?, refused(1, NOT_HELD));
    assert_eq!(talk.call(2, 9, CallWork::Rank { pairs: rows })?, refused(2, NOT_HELD));
    let crops = vec![CropAsked { task: DecoderTask::Text, picture: crop()? }];
    assert_eq!(talk.call(3, 9, CallWork::Read { crops })?, refused(3, NOT_HELD));
    assert_eq!(talk.call(4, 9, CallWork::Describe { crops: vec![crop()?] })?, refused(4, NOT_HELD));
    let turned = talk.asked(&WorkerOrder::Turn { model: 9 })?;
    assert_eq!(turned, WorkerNews::Failed { call: 0, model: 9, reason: NOT_HELD.to_owned() });
    Ok(())
}

#[test]
fn a_call_of_more_rows_than_the_model_takes_is_refused_with_the_count_and_the_model_stays_loaded() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Embedding, &model_folder(&folder, &package))?;
    let rows = vec![vec![1, 2]; 65];
    let crowded = talk.call(3, HELD, CallWork::Encode { rows })?;
    let reason = "65 rows in one call, where this model takes 64: send fewer at once";
    assert_eq!(crowded, refused(3, reason));
    let after = talk.call(4, HELD, CallWork::Encode { rows: vec![vec![1]] })?;
    assert!(matches!(after, WorkerNews::Answer(ModelAnswer { id: 4, .. })), "{after:?}");
    Ok(())
}

#[test]
fn what_the_caller_got_wrong_is_refused_and_the_model_stays_loaded() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Embedding, &model_folder(&folder, &package))?;
    let long = vec![1; usize::try_from(package.formula().most_tokens)? + 1];
    let asked = [
        CallWork::Encode { rows: vec![Vec::new()] },
        CallWork::Encode { rows: vec![long] },
        CallWork::Encode { rows: vec![vec![1, 100_000]] },
        CallWork::Rank { pairs: vec![vec![1, 2]] },
    ];
    for (id, work) in (1_u64..).zip(asked) {
        let answered = talk.call(id, HELD, work)?;
        assert!(matches!(&answered, WorkerNews::Refused { call, .. } if *call == id), "{answered:?}");
    }
    let fine = talk.answered(9, HELD, CallWork::Encode { rows: vec![vec![1, 5, 2]] })?;
    assert!(matches!(fine, AnswerWork::Vectors { .. }));
    Ok(())
}

#[test]
fn a_package_that_does_not_load_is_told_with_its_reason_and_the_worker_goes_on() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let good = model_folder(&folder, &package);
    let empty = tempfile::tempdir()?;
    let lines = lines_bench()?;
    let altered = tempfile::tempdir()?;
    write(altered.path(), TinyModel::Qwen3)?;
    let spoiled = sift_testkit::tiny::packaged(altered.path(), TinyModel::Qwen3)?;
    let weights = spoiled.join("graphs.cpu").join("weights.safetensors");
    let mut bytes = fs::read(&weights)?;
    if let Some(last) = bytes.last_mut() {
        *last ^= 1;
    }
    fs::write(&weights, bytes)?;
    let mut talk = greeted()?;
    let cases = [
        (ModelKind::Embedding, empty.path().to_owned(), "holds no model package"),
        (ModelKind::Embedding, spoiled, "but its contents hash to"),
        (ModelKind::Layout, lines.folder(), "`package.json` cannot be used"),
    ];
    for (kind, path, why) in cases {
        let answered = talk.asked(&loading(HELD, kind, &path, graph_form(), 0))?;
        let WorkerNews::Failed { call: 0, model: HELD, reason } = answered else {
            return Err(format!("not failed: {answered:?}").into());
        };
        assert!(reason.contains(why), "{why}: {reason}");
    }
    assert_eq!(talk.loaded(HELD, ModelKind::Embedding, &good)?, rows_facts(&package, ROWS));
    Ok(())
}

#[test]
fn a_form_whose_provider_is_not_there_is_refused_with_the_way_out() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let path = model_folder(&folder, &package);
    let mut talk = greeted()?;
    let engine = ModelForm::Engine { folder: "nowhere".to_owned() };
    for (form, provider) in [(engine, TENSORRT_PROVIDER), (prepared_under(&path), RTX_PROVIDER)] {
        let answered = talk.asked(&loading(HELD, ModelKind::Embedding, &path, form, 0))?;
        let WorkerNews::Failed { reason, .. } = answered else { return Err("not failed".into()) };
        assert!(reason.contains(provider) && reason.contains("it is not there: `sift setup` brings"), "{reason}");
    }
    Ok(())
}

pub(crate) const CARD_NAMED: &str = "Fictional GPU 9000 with the driver 610.5";

pub(crate) fn prepared_under(package: &Path) -> ModelForm {
    let folder = place_under(package, "");
    ModelForm::Prepared { folder: folder.to_string_lossy().into_owned(), device: CARD_NAMED.to_owned() }
}

pub(crate) fn place_under(package: &Path, part: &str) -> PathBuf {
    let place = prepared_place(&prepared_engines(package, "Fictional GPU 9000"), 0);
    if part.is_empty() { place } else { place.join(part) }
}

pub(crate) fn with_libraries(libraries: &Path, searched: &Path) -> Result<Talk, Box<dyn std::error::Error>> {
    let mut command = program()?;
    command.arg("--libraries").arg(libraries).env(sift_start::SEARCH_PATH, searched);
    Talk::of(command)
}

pub(crate) const MADE_ANEW: &str = "; what had been prepared of it for this device was being made anew: preparing it \
                                   had not been finished";

#[test]
fn the_rtx_provider_is_taken_from_the_folder_of_the_libraries_and_what_it_had_prepared_is_prepared_anew() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let path = model_folder(&folder, &package);
    let prepared = place_under(&path, "rows");
    fs::create_dir_all(&prepared)?;
    fs::write(prepared.join("context.onnx"), graph::pooled()?)?;
    let libraries = tempfile::tempdir()?;
    let plugin = libraries.path().join(RTX_PROVIDER);
    fs::write(&plugin, b"no library")?;
    let mut talk = with_libraries(libraries.path(), libraries.path())?;
    let answered = talk.asked(&loading(HELD, ModelKind::Embedding, &path, prepared_under(&path), 0))?;
    let WorkerNews::Failed { reason, .. } = answered else { return Err("not failed".into()) };
    assert!(reason.starts_with("the runtime failed: ") && reason.contains(&plugin.display().to_string()), "{reason}");
    assert!(reason.ends_with(MADE_ANEW), "{reason}");
    assert!(!prepared.exists());
    Ok(())
}

#[test]
fn the_worker_holds_sixteen_models_and_says_so_of_one_more() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let path = model_folder(&folder, &package);
    let mut talk = greeted()?;
    let most = u32::try_from(MOST_MODELS_HELD)?;
    for held in 1..=most {
        talk.loaded(held, ModelKind::Embedding, &path)?;
    }
    let past = most.saturating_add(1);
    let full = talk.asked(&loading(past, ModelKind::Embedding, &path, graph_form(), 0))?;
    let reason = "too many models wait to be loaded".to_owned();
    assert_eq!((most, full), (16, WorkerNews::Failed { call: 0, model: past, reason }));
    talk.loaded(1, ModelKind::Embedding, &path)?;
    Ok(())
}

pub(crate) fn named_by_contents(fixture: &crate::session::Fixture) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let name = Package::identity(&Disk::from(clock), &fixture.folder, deadline)?;
    let renamed = fixture.folder.with_file_name(name.to_string());
    fs::rename(&fixture.folder, &renamed)?;
    Ok(renamed)
}

#[test]
fn a_package_whose_reference_holds_more_short_cases_than_a_call_takes_still_loads() -> Tested {
    let rows: Vec<Vec<u32>> = (0..70).map(|place| vec![1 + place % 3, 2 + place % 4]).collect();
    let embedding =
        placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 0.99), &embedding_reference(&rows)?)?;
    let mut scored = Vec::new();
    for place in 0..130_u32 {
        let row = vec![1 + place % 3, 2 + place % 4];
        scored.push(Sample { output: vec![graph::expected_score(&row)?], row });
    }
    let ranking = placed(&graph::scored()?, &recipe("ranking", 1, "scores", 0.99), &reference(1, scored)?)?;
    let mut talk = greeted()?;
    let facts = talk.loaded(1, ModelKind::Embedding, &named_by_contents(&embedding)?)?;
    assert_eq!(facts.most_rows, ROWS);
    let ranked = talk.loaded(2, ModelKind::Ranking, &named_by_contents(&ranking)?)?;
    assert_eq!(ranked.most_rows, PAIRS);
    Ok(())
}

#[test]
fn a_run_without_a_vector_even_for_a_row_of_the_reference_fails_the_call_and_puts_the_model_out() -> Tested {
    let pair = [vec![1_u32], vec![2]];
    let fixture =
        placed(&graph::lonely()?, &recipe("embedding", graph::WIDTH, "lonely", 0.99), &embedding_reference(&pair)?)?;
    let folder = named_by_contents(&fixture)?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Embedding, &folder)?;
    let failed = talk.call(5, HELD, CallWork::Encode { rows: vec![vec![1, 5, 2]] })?;
    let reason = "the graph answered a value that is not a number".to_owned();
    assert_eq!(failed, WorkerNews::Failed { call: 5, model: HELD, reason });
    let after = talk.call(6, HELD, CallWork::Encode { rows: pair.to_vec() })?;
    assert_eq!(after, refused(6, NOT_HELD));
    Ok(())
}

#[test]
fn the_runtime_leaves_no_identifier_and_no_events_in_the_home_of_the_user() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let user = tempfile::tempdir()?;
    let mut command = program()?;
    homes::of_a_user(&mut command, user.path());
    let mut talk = Talk::of(command)?;
    talk.asked(&hello())?;
    talk.tell(&loading(HELD, ModelKind::Embedding, &model_folder(&folder, &package), graph_form(), 0))?;
    talk.hear()?;
    talk.tell(&called(8, HELD, CallWork::Encode { rows: vec![vec![1, 2]] }))?;
    talk.hear()?;
    let ended = talk.finish()?;
    assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
    let left = fs::read_dir(user.path())?.map(|entry| Ok(entry?.file_name())).collect::<std::io::Result<Vec<_>>>()?;
    assert!(left.is_empty(), "{left:?}");
    Ok(())
}
