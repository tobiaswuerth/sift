use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::{Value, json};
use sift_cli::arguments::Hardware;
use sift_core::time::Deadline;
use sift_engine::config::{AgentNamed, Config, ModelChoice};
use sift_engine::reply::{ModelStatus, PROCESSOR_WORD};
use sift_fetch::transport::{Arrival, Download, Served, Unreached};
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_model::reading_offer::{READER_NAME, ReadingOffer};
use sift_testkit::depot::Depot;
use sift_testkit::reading_models::lay_stubs;

use crate::hanging::files;
use crate::named::PART_NAMES;
use crate::rig::{Tested, at, text};
use crate::scene::{Scene, at_step, beside_a_reader, defaults, kept, last, on, states, verifying};
use crate::stationed::{ADDRESS, AGENT, PROGRAM, at_agent, files_under};
use crate::wheels::{gpu, served};

const RESTS: &str = "it is loaded once pages wait to be read";

type Built<T> = Result<T, Box<dyn std::error::Error>>;

fn set_folder(scene: &Scene) -> Built<PathBuf> {
    let offer = ReadingOffer::among(scene.counter.entries()).ok_or("an offer")?;
    Ok(scene.counter.home.folder.join("packages").join(offer.folder()))
}

fn whole(scene: &Scene) -> Built<Config> {
    Ok(Config { reader: ModelChoice::Package(set_folder(scene)?), ..scene.whole() })
}

fn downloads(told: &str) -> Built<Vec<Value>> {
    let lines = told.lines().map(serde_json::from_str).collect::<Result<Vec<Value>, _>>()?;
    let brought = lines.iter().filter(|line| at(line, "/step") == json!("download"));
    Ok(brought.map(|line| json!([at(line, "/package"), at(line, "/state")])).collect())
}

fn asked(scene: &Scene) -> Vec<usize> {
    scene.counter.parts.iter().map(|depot| depot.asked().len()).collect()
}

#[test]
fn a_fresh_home_gets_the_four_parts_of_the_reading_model_by_name_and_is_set_to_the_folder_that_holds_them() -> Tested {
    let scene = beside_a_reader()?;
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready.clone(), scene.counter.home.read()?), (Ok(true), whole(&scene)?), "{}", seen.told);
    let brought = PART_NAMES.map(|name| json!([name, "brought"]));
    assert_eq!(downloads(&seen.told)?.get(1..), Some(brought.as_slice()));
    let set = json!({"step": "reader", "package": READER_NAME, "state": "set"});
    assert_eq!(at_step(&seen.told, "reader")?, set);
    let folder = set_folder(&scene)?;
    let deadline = Deadline::within(scene.counter.home.clock.as_ref(), std::time::Duration::from_secs(60));
    let model = ReadingFolder::open(scene.counter.home.files.as_ref(), &folder, Trust::Contents, deadline)?;
    assert_eq!((model.parts().len(), folder.file_name()), (4, Some(model.weights().to_string().as_ref())));
    for (depot, part) in scene.counter.parts.iter().zip(model.parts()) {
        assert_eq!(part.name.to_string(), depot.entry().hash);
        assert_eq!(files_under(part.folder)?.len(), depot.entry().files.len());
    }
    Ok(())
}

#[test]
fn a_second_setup_keeps_the_reading_model_and_asks_the_host_for_nothing() -> Tested {
    let scene = beside_a_reader()?;
    scene.run(&defaults(), None);
    let (dials, before, first) = (scene.counter.dials.get(), scene.counter.home.read()?, asked(&scene));
    let again = scene.run(&defaults(), None);
    assert_eq!(at_step(&again.told, "reader")?, json!({"step": "reader", "package": READER_NAME, "state": "kept"}));
    assert_eq!((again.ready, scene.counter.dials.get(), asked(&scene)), (Ok(true), dials, first));
    assert_eq!(scene.counter.home.read()?, before);
    Ok(())
}

#[test]
fn none_and_a_folder_of_ones_own_stay_as_they_are_set_and_no_reading_model_is_fetched() -> Tested {
    let scene = beside_a_reader()?;
    let folder = scene.place("own");
    lay_stubs(&files(), &folder, "one")?;
    for reader in [ModelChoice::Without, ModelChoice::Package(folder)] {
        scene.counter.home.write(&Config { reader: reader.clone(), ..kept() })?;
        let seen = scene.run(&defaults(), None);
        assert_eq!(
            (seen.ready, scene.counter.home.read()?),
            (Ok(true), Config { reader: reader.clone(), ..scene.whole() })
        );
        let told = at_step(&seen.told, "reader")?;
        let shown =
            reader.package().map_or(Value::Null, |_folder| json!(format!("PLACE{}own", std::path::MAIN_SEPARATOR)));
        assert_eq!((at(&told, "/package"), at(&told, "/state")), (shown, json!("kept")));
    }
    assert_eq!(asked(&scene), [0; 4]);
    Ok(())
}

fn all_but_lines(depot: &Depot, asked: &Download<'_>) -> Result<Arrival, Unreached> {
    if asked.address.contains("tiny-lines") {
        return Ok(Arrival { answered: Served::Refused(401), body: Box::new(io::empty()) });
    }
    served(depot, asked)
}

#[test]
fn a_part_that_does_not_come_leaves_the_reading_model_unset_and_the_next_setup_brings_that_part_alone() -> Tested {
    let mut scene = Scene { serving: all_but_lines, ..beside_a_reader()? };
    let seen = scene.run(&defaults(), None);
    let ended = json!({"step": "ready", "ready": false, "missing": ["tiny-lines"], "next": "sift setup"});
    assert_eq!((seen.ready, last(&seen.told)?), (Ok(false), ended));
    assert_eq!(at_step(&seen.told, "reader")?, json!({"step": "reader", "package": null, "state": "kept"}));
    assert_eq!(scene.counter.home.read()?, scene.whole());
    scene.serving = served;
    let again = scene.run(&defaults(), None);
    assert_eq!(downloads(&again.told)?, [json!(["tiny-lines", "brought"])]);
    assert_eq!((again.ready, scene.counter.home.read()?), (Ok(true), whole(&scene)?));
    Ok(())
}

#[test]
fn a_part_that_was_altered_is_brought_anew_on_request_and_the_others_stay() -> Tested {
    let scene = beside_a_reader()?;
    scene.run(&defaults(), None);
    let layout = scene.counter.parts.get(1).ok_or("the layout's depot")?;
    let altered = set_folder(&scene)?.join(layout.entry().hash).join("cpu").join("layout.onnx");
    fs::write(&altered, "changed")?;
    assert_eq!(downloads(&scene.run(&defaults(), None).told)?, Vec::<Value>::new());
    let seen = scene.run(&verifying(defaults()), None);
    assert_eq!(downloads(&seen.told)?, [json!(["tiny-layout", "brought"])]);
    assert_eq!((seen.ready, fs::read(&altered)?), (Ok(true), layout.bytes("cpu/layout.onnx")?));
    Ok(())
}

#[test]
fn a_home_that_was_moved_finds_its_reading_model_again_and_names_the_new_place() -> Tested {
    let scene = beside_a_reader()?;
    scene.run(&defaults(), None);
    let offer = ReadingOffer::among(scene.counter.entries()).ok_or("an offer")?;
    let before = scene.place("before").join("packages").join(offer.folder());
    scene.counter.home.write(&Config { reader: ModelChoice::Package(before), ..scene.whole() })?;
    let dials = scene.counter.dials.get();
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), whole(&scene)?));
    assert_eq!(scene.counter.dials.get(), dials);
    Ok(())
}

#[test]
fn beside_an_agent_only_the_recipes_of_the_reading_model_come_here_and_its_agent_fetches_the_rest() -> Tested {
    let scene = Scene { gpu: Ok(gpu(24, "sm89")), ..beside_a_reader()? };
    let seen = scene.run(&at_agent(AGENT), None);
    let agent = Some(AgentNamed::parse(AGENT)?);
    let wanted = Config { agent, route: None, ..whole(&scene)? };
    assert_eq!((seen.ready.clone(), scene.counter.home.read()?), (Ok(true), wanted), "{}", seen.told);
    let folder = set_folder(&scene)?;
    for depot in scene.counter.parts.iter() {
        assert_eq!(files_under(&folder.join(depot.entry().hash))?, ["package.json"]);
    }
    let why = format!(
        "runs on the agent at {ADDRESS}, which that machine starts with {PROGRAM} once `sift setup` has run there; that \
         agent fetches the model's files itself where it lacks them"
    );
    let set = json!({"step": "reader", "package": READER_NAME, "state": "set", "why": why});
    assert_eq!(at_step(&seen.told, "reader")?, set);
    assert!(scene.built.borrow().is_empty());
    let steps: Vec<Value> = states(&seen.told)?.iter().map(|line| at(line, "/0")).collect();
    let downloaded = ["download"; 4];
    let order =
        [&["home", "download", "model", "ranker"], downloaded.as_slice(), &["reader", "start", "start", "ready"]];
    assert_eq!(steps, order.concat().iter().map(|step| json!(step)).collect::<Vec<_>>());
    let again = scene.run(&defaults(), None);
    assert_eq!((again.ready, downloads(&again.told)?), (Ok(true), Vec::new()));
    let back = scene.run(&on(Hardware::Cpu), None);
    assert_eq!((back.ready, scene.counter.home.read()?), (Ok(true), whole(&scene)?));
    Ok(())
}

#[test]
fn a_model_of_ones_own_beside_an_agent_needs_no_more_here_than_the_engine_reads_of_it() -> Tested {
    let scene = beside_a_reader()?;
    let bare = scene.place("bare");
    for depot in scene.counter.parts.iter() {
        let place = bare.join(depot.entry().hash);
        fs::create_dir_all(&place)?;
        fs::write(place.join("package.json"), depot.bytes("package.json")?)?;
    }
    let words = scene.place("words").join(scene.counter.depot.entry().hash);
    fs::create_dir_all(&words)?;
    for name in ["package.json", "tokenizer.json"] {
        fs::write(words.join(name), scene.counter.depot.bytes(name)?)?;
    }
    let (model, reader) = (ModelChoice::Package(words), ModelChoice::Package(bare));
    let agent = Some(AgentNamed::parse(AGENT)?);
    let set = Config { model, reader, agent, ..Config::default() };
    scene.counter.home.write(&set)?;
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready.clone(), scene.counter.home.read()?), (Ok(true), set), "{}", seen.told);
    assert_eq!(scene.counter.dials.get(), 0);
    let near = scene.run(&on(Hardware::Cpu), None);
    let failed = states(&near.told)?.into_iter().filter(|line| at(line, "/1") == json!("failed"));
    let wanted = [json!(["model", "failed"]), json!(["reader", "failed"])];
    assert_eq!((near.ready, failed.collect::<Vec<_>>()), (Ok(false), wanted.to_vec()));
    Ok(())
}

struct Judged {
    ready: bool,
    start: Value,
    missing: Value,
}

fn judged(gigabytes: u64, stands: fn() -> ModelStatus) -> Built<Judged> {
    let scene = Scene { gpu: Ok(gpu(gigabytes, "sm89")), reader: stands, ..Scene::begin()? };
    let folder = scene.place("own");
    lay_stubs(&files(), &folder, "one")?;
    let (model, reader) = (ModelChoice::Without, ModelChoice::Package(folder));
    scene.counter.home.write(&Config { model, reader, ..Config::default() })?;
    let seen = scene.run(&defaults(), None);
    let missing = at(&last(&seen.told)?, "/missing");
    Ok(Judged { ready: seen.ready?, start: at_step(&seen.told, "start")?, missing })
}

const fn unloaded() -> ModelStatus {
    ModelStatus::Unloaded
}

fn at_work() -> ModelStatus {
    ModelStatus::Ready { device: PROCESSOR_WORD.to_owned(), note: Some("no engine fits".to_owned()) }
}

#[test]
fn the_reading_model_is_not_loaded_by_setup_and_its_line_says_when_it_is() -> Tested {
    for gigabytes in [1, 24] {
        let Judged { ready, start, .. } = judged(gigabytes, unloaded)?;
        assert_eq!((ready, at(&start, "/state"), at(&start, "/why")), (true, json!("awaited"), json!(RESTS)));
        assert_eq!(at(&start, "/device"), Value::Null, "{gigabytes}");
    }
    Ok(())
}

#[test]
fn on_the_route_that_prepares_the_models_the_reading_models_line_says_that_its_first_load_takes_minutes() -> Tested {
    let why = format!("{RESTS}, which takes some minutes the first time, as it is prepared for this GPU then");
    let Judged { ready, start, .. } = judged(8, unloaded)?;
    assert_eq!((ready, at(&start, "/state"), at(&start, "/why")), (true, json!("awaited"), json!(why)));
    Ok(())
}

#[test]
fn a_reading_model_at_work_on_the_processor_is_a_fault_on_every_route_of_the_gpu() -> Tested {
    for (gigabytes, missing) in [(1, json!([])), (8, json!(["rtx"])), (24, json!(["tensorrt"]))] {
        let told = judged(gigabytes, at_work)?;
        assert_eq!((at(&told.start, "/device"), at(&told.start, "/state")), (json!(PROCESSOR_WORD), json!("done")));
        assert_eq!((told.ready, told.missing), (missing == json!([]), missing), "{gigabytes}");
    }
    Ok(())
}

#[test]
fn a_person_is_told_of_the_reading_model_among_the_others_and_what_comes_here_beside_an_agent() -> Tested {
    let scene = beside_a_reader()?;
    let far = scene.run(&at_agent(AGENT), None);
    let words = |depot: &Depot| depot.entry().words().map(|pin| pin.length).sum::<u64>();
    let told = far.told.lines().filter(|line| line.contains("\"step\":\"download\"")).map(serde_json::from_str);
    let bytes = told.map(|line| line.map(|line: Value| at(&line, "/bytes"))).collect::<Result<Vec<Value>, _>>()?;
    let recipes = std::iter::once(scene.counter.depot.as_ref()).chain(scene.counter.parts.iter()).map(words);
    assert_eq!(bytes, recipes.map(|length| json!(length)).collect::<Vec<_>>());
    let seen = scene.run(&on(Hardware::Cpu), Some("\n"));
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    for said in [format!("\n  {READER_NAME} waits: {RESTS}\n"), format!("\n  Models     tiny-offered, {READER_NAME}\n")]
    {
        assert!(seen.said.contains(&said), "{said}: {}", seen.said);
    }
    scene.run(&at_agent(AGENT), None);
    let again = scene.run(&defaults(), Some("\n\n"));
    let kept = format!("  keep  as it is set: the embedding model, the reading model on the agent at {ADDRESS}\n");
    assert!(again.said.contains(&kept), "{}", again.said);
    Ok(())
}

#[test]
fn a_new_reading_model_leaves_a_sync_to_do_where_every_folder_was_read() -> Tested {
    let scene = beside_a_reader()?;
    let folder = scene.place("notes");
    let collections = [("notes".to_owned(), sift_engine::config::Origin::Folder(folder.clone()))].into();
    scene.run(&defaults(), None);
    scene.counter.home.write(&Config { collections, reader: ModelChoice::Open, ..scene.whole() })?;
    crate::scene::published(&scene.counter.home, "notes", &folder)?;
    let nexts = [(), ()].map(|()| last(&scene.run(&defaults(), None).told).map(|line| at(&line, "/next")));
    let [first, second] = nexts;
    assert_eq!((first?, second?), (json!("sift sync"), Value::Null));
    assert_eq!(text(&folder), text(&scene.place("notes")));
    Ok(())
}
