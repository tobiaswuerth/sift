use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sift_cli::arguments::{Caution, SetupArguments};
use sift_engine::config::{Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_engine::home::RUNTIMES;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_fetch::transport::{Arrival, Served};
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_store::lock::Lock;
use sift_testkit::golden::assert_golden;

use crate::rig::{Tested, at};
use crate::scene::{NO_GPU, Scene, at_step, last, states};
use crate::wheels::{ENGINE_LICENCE, ENGINE_MARK, ENGINE_TEXT, PROVIDER_AT, PROVIDER_LICENCE, gpu, served};

const LARGE: u64 = 24;
const SMALL: u64 = 8;

fn on(gigabytes: u64) -> Result<Scene, Box<dyn std::error::Error>> {
    let mut scene = Scene::begin()?;
    scene.gpu = Ok(gpu(gigabytes, "sm89"));
    Ok(scene)
}

fn plain() -> SetupArguments {
    let none = Some(PathBuf::from("none"));
    SetupArguments {
        collections: vec!["none".to_owned()],
        model: none.clone(),
        ranker: none,
        ..SetupArguments::default()
    }
}

fn routed(route: &str, licences: &[&str]) -> SetupArguments {
    let accept = licences.iter().map(|name| (*name).to_owned()).collect();
    SetupArguments { route: Some(route.to_owned()), accept, ..plain() }
}

fn folders(scene: &Scene) -> Result<Vec<String>, io::Error> {
    let runtimes = scene.counter.home.folder.join(RUNTIMES);
    let Ok(listed) = fs::read_dir(runtimes) else { return Ok(Vec::new()) };
    let names = listed.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()));
    let mut names = names.collect::<Result<Vec<String>, io::Error>>()?;
    names.retain(|name| name != ".staging");
    names.sort_unstable();
    Ok(names)
}

fn only_folder(scene: &Scene) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let names = folders(scene)?;
    let [name] = names.as_slice() else { return Err(format!("one folder: {names:?}").into()) };
    Ok(scene.counter.home.folder.join(RUNTIMES).join(name))
}

fn refusal(ready: Result<bool, Fault>) -> String {
    ready.err().map_or_default(|fault| fault.to_string())
}

#[test]
fn a_person_with_a_gpu_is_offered_its_routes_reads_the_licence_and_gets_the_libraries() -> Tested {
    let scene = on(LARGE)?;
    let seen = scene.run(&SetupArguments::default(), Some("NOTES\n\n\n\nnone\nnone\nshow\nyes\n"));
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "setup-gpu-questions.txt", &seen.said);
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "setup-gpu-lines.txt", &seen.told);
    let wanted = Config {
        model: ModelChoice::Without,
        ranker: ModelChoice::Without,
        route: Some(ModelRoute::TensorRt),
        licences: [(ENGINE_LICENCE.to_owned(), ENGINE_MARK.to_owned())].into(),
        ..scene.kept()
    };
    assert_eq!(scene.counter.home.read()?, wanted);
    let folder = only_folder(&scene)?;
    assert_eq!(fs::read_to_string(folder.join("licences").join("engine.txt"))?, ENGINE_TEXT);
    assert_eq!(fs::read_to_string(folder.join("builder_sm89.bin"))?, "a builder for sm89");
    assert!(!folder.join("builder_sm120.bin").try_exists()?);
    Ok(())
}

#[test]
fn a_route_that_does_not_fit_the_gpu_is_told_with_its_reason_and_a_declined_licence_leaves_the_cpu() -> Tested {
    let scene = on(SMALL)?;
    let seen = scene.run(&SetupArguments::default(), Some("\ntensorrt\n\nnone\nnone\n\n"));
    let barred = "tensorrt  is not offered: the GPU has 8.0 GB of memory, and it needs 15.0 GB";
    assert!(seen.said.contains(barred), "{}", seen.said);
    let asked_again = "the route `tensorrt` is not offered here: the GPU has 8.0 GB of memory, and it needs 15.0 GB: \
                       give another route, as cpu";
    assert!(seen.said.contains(asked_again), "{}", seen.said);
    let libraries = at_step(&seen.told, "libraries")?;
    let why = "not every licence of these libraries is accepted in this home: `sift setup --route rtx --accept \
               Harbour-Provider` accepts them";
    assert_eq!((at(&libraries, "/state"), at(&libraries, "/why")), (json!("declined"), json!(why)));
    assert_eq!(at_step(&seen.told, "route")?, json!({"step": "route", "route": "cpu", "state": "set"}));
    assert_eq!((seen.ready, scene.counter.dials.get()), (Ok(true), 0));
    assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::Cpu));
    Ok(())
}

#[test]
fn without_a_usable_gpu_nothing_is_asked_about_the_route_and_the_cpu_is_set_with_the_reason() -> Tested {
    let old = Gpu { driver: "472.12".to_owned(), ..gpu(SMALL, "sm89") };
    let amiss = "tensorrt is not offered: the GPU's driver is 472.12, and it needs 580 or a newer one; rtx is not \
                 offered: the GPU's driver is 472.12, and it needs 580.88 or a newer one";
    for (found, why) in [(Err(Fault::Failed(NO_GPU.to_owned())), NO_GPU), (Ok(old), amiss)] {
        let mut scene = Scene::begin()?;
        scene.gpu = found;
        let asked = scene.run(&SetupArguments::default(), Some("\nnone\nnone\n"));
        assert!(asked.said.contains(&format!("The models will run on the processor: {why}")), "{}", asked.said);
        assert!(!asked.said.contains("The route"), "{}", asked.said);
        let mut scene = Scene { counter: Scene::begin()?.counter, ..scene };
        let told = scene.run(&plain(), None);
        let wanted = json!({"step": "route", "route": "cpu", "state": "set", "why": why});
        assert_eq!((at_step(&asked.told, "route")?, at_step(&told.told, "route")?), (wanted.clone(), wanted));
        assert_eq!((asked.ready, told.ready), (Ok(true), Ok(true)));
        scene.gpu = Ok(gpu(LARGE, "sm89"));
        assert_eq!(states(&scene.run(&SetupArguments::default(), None).told)?.first(), Some(&json!(["route", "kept"])));
    }
    Ok(())
}

#[test]
fn an_agent_with_a_gpu_is_refused_until_it_names_the_route_and_accepts_its_licence() -> Tested {
    let scene = on(LARGE)?;
    let all = "nobody is here to ask, and nothing was changed: give --collection NAME=FOLDER, --route ROUTE, --model \
               PACKAGE, --ranker PACKAGE (each may be `none` but the route), or --defaults";
    let refusals = [
        (SetupArguments::default(), all),
        (plain(), "nobody is here to ask, and nothing was changed: give --route ROUTE, or --defaults"),
        (
            routed("tensorrt", &[]),
            "nobody is here to ask, and nothing was changed: to download the libraries of `tensorrt` the licence must \
             be accepted: give --accept Harbour-Engine",
        ),
        (
            routed("tensorrt", &[PROVIDER_LICENCE]),
            "nobody is here to ask, and nothing was changed: to download the lib",
        ),
    ];
    for (flags, reason) in refusals {
        let said = refusal(scene.run(&flags, None).ready);
        assert!(said.starts_with(reason), "{said}");
    }
    assert_eq!((scene.counter.dials.get(), scene.counter.home.folder.try_exists()?), (0, false));
    let seen = scene.run(&routed("tensorrt", &["harbour-engine"]), None);
    assert_eq!((seen.ready, scene.counter.home.read()?.route), (Ok(true), Some(ModelRoute::TensorRt)));
    Ok(())
}

#[test]
fn the_defaults_take_the_fastest_route_whose_licence_is_accepted_and_accept_none() -> Tested {
    let scene = on(LARGE)?;
    let defaults = |licences: &[&str]| SetupArguments { defaults: true, route: None, ..routed("", licences) };
    let bare = scene.run(&defaults(&[]), None);
    let told = [at_step(&bare.told, "libraries")?, at_step(&bare.told, "route")?];
    let shown = told.iter().map(|line| json!([at(line, "/route"), at(line, "/state")])).collect::<Vec<Value>>();
    assert_eq!(shown, [json!(["tensorrt", "declined"]), json!(["cpu", "set"])]);
    assert_eq!((bare.ready, scene.counter.dials.get()), (Ok(true), 0));
    let another = on(LARGE)?;
    let agreed = another.run(&defaults(&[PROVIDER_LICENCE]), None);
    assert_eq!((agreed.ready, another.counter.home.read()?.route), (Ok(true), Some(ModelRoute::Rtx)));
    let marks = another.counter.home.read()?.licences;
    assert_eq!(marks, [(PROVIDER_LICENCE.to_owned(), PROVIDER_AT.to_owned())].into());
    Ok(())
}

#[test]
fn a_check_names_the_libraries_and_the_route_and_brings_nothing() -> Tested {
    let scene = on(LARGE)?;
    let checking = SetupArguments { caution: Caution { check: true, verify: false }, ..routed("rtx", &[]) };
    let seen = scene.run(&checking, None);
    let shown = states(&seen.told)?;
    assert_eq!(shown.get(..2), Some([json!(["libraries", "wanted"]), json!(["route", "wanted"])].as_slice()));
    assert_eq!((seen.ready, scene.counter.dials.get()), (Ok(false), 0));
    assert!(!scene.counter.home.folder.try_exists()?);
    Ok(())
}

#[test]
fn a_fetch_that_was_cut_short_leaves_the_route_as_it_was_and_the_next_call_ends_it_unasked() -> Tested {
    let mut scene = on(LARGE)?;
    scene.serving = |depot, asked| {
        let Arrival { body, .. } = served(depot, asked)?;
        let body = Box::new(io::Read::take(body, 4));
        Ok(Arrival { answered: Served::Part { from: asked.from }, body })
    };
    let cut = scene.run(&routed("rtx", &[PROVIDER_LICENCE]), None);
    let libraries = at_step(&cut.told, "libraries")?;
    let why = at(&libraries, "/why").as_str().unwrap_or_default().to_owned();
    assert!(why.starts_with("the connection ended after 4 of 12 bytes of `provider.bin`"), "{why}");
    assert_eq!(at(&libraries, "/state"), json!("failed"));
    assert_eq!(at_step(&cut.told, "route")?, json!({"step": "route", "route": "cpu", "state": "kept"}));
    let next = "sift setup --route rtx --accept Harbour-Provider";
    assert_eq!(last(&cut.told)?, json!({"step": "ready", "ready": false, "missing": ["rtx"], "next": next}));
    assert_eq!((cut.ready, scene.counter.home.read()?.route), (Ok(false), None));
    scene.serving = served;
    let whole = scene.run(&SetupArguments { route: Some("rtx".to_owned()), ..SetupArguments::default() }, None);
    assert_eq!(whole.ready, Ok(true), "{}", whole.told);
    assert_eq!(at(&at_step(&whole.told, "libraries")?, "/state"), json!("brought"));
    assert_eq!(fs::read_to_string(only_folder(&scene)?.join("provider.bin"))?, "the provider");
    Ok(())
}

#[test]
fn a_home_that_never_chose_a_route_is_told_what_this_machine_offers_and_how_to_get_it() -> Tested {
    let scene = on(SMALL)?;
    scene.run(&SetupArguments { route: None, defaults: true, ..plain() }, None);
    fs::write(
        scene.counter.home.folder.join("sift.toml"),
        "[model]\npackage = \"none\"\n[ranker]\npackage = \"none\"\n",
    )?;
    let seen = scene.run(&SetupArguments::default(), None);
    let why = "no route was chosen, and this machine offers rtx";
    assert_eq!(at_step(&seen.told, "route")?, json!({"step": "route", "route": "cpu", "state": "kept", "why": why}));
    let next = "sift setup --route rtx --accept Harbour-Provider";
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": ["rtx"], "next": next}));
    Ok(())
}

#[test]
fn libraries_that_are_here_are_kept_and_altered_ones_are_brought_anew_on_request() -> Tested {
    let mut scene = on(LARGE)?;
    scene.run(&routed("rtx", &[PROVIDER_LICENCE]), None);
    let library = only_folder(&scene)?.join("provider.bin");
    fs::write(&library, "the PROVIDER")?;
    let kept = scene.run(&SetupArguments::default(), None);
    assert_eq!(states(&kept.told)?.first(), Some(&json!(["libraries", "kept"])));
    assert_eq!((kept.ready, scene.counter.dials.get()), (Ok(true), 1));
    let verifying = SetupArguments { caution: Caution { check: false, verify: true }, ..SetupArguments::default() };
    let brought = scene.run(&verifying, None);
    assert_eq!(states(&brought.told)?.first(), Some(&json!(["libraries", "brought"])));
    assert_eq!((fs::read_to_string(&library)?, scene.counter.dials.get()), ("the provider".to_owned(), 2));
    fs::remove_dir_all(library.parent().ok_or("a folder")?)?;
    scene.gpu = Err(Fault::Failed(NO_GPU.to_owned()));
    let lost = scene.run(&SetupArguments::default(), None);
    let why = format!("its libraries do not lie in this home, and sift has none to bring: {NO_GPU}");
    let wanted = json!({"step": "route", "route": "rtx", "state": "kept", "why": why});
    assert_eq!(at_step(&lost.told, "route")?, wanted);
    Ok(())
}

#[test]
fn libraries_that_are_gone_and_whose_licence_was_taken_back_are_named_as_missing() -> Tested {
    let scene = on(LARGE)?;
    scene.run(&routed("rtx", &[PROVIDER_LICENCE]), None);
    fs::remove_dir_all(only_folder(&scene)?)?;
    let settings = "[runtime]\ndevice = \"rtx\"\n[licences]\nHarbour-Provider = \"an older text\"\n[model]\n\
                    package = \"none\"\n[ranker]\npackage = \"none\"\n";
    fs::write(scene.counter.home.folder.join("sift.toml"), settings)?;
    let seen = scene.run(&SetupArguments::default(), None);
    assert_eq!(at(&at_step(&seen.told, "libraries")?, "/state"), json!("declined"));
    assert_eq!(at_step(&seen.told, "route")?, json!({"step": "route", "route": "rtx", "state": "kept"}));
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/missing")), (Ok(false), json!(["rtx"])));
    Ok(())
}

#[test]
fn a_setup_that_brought_libraries_erases_the_ones_no_route_uses_unless_an_engine_holds_the_home() -> Tested {
    let scene = on(LARGE)?;
    let runtimes = scene.counter.home.folder.join(RUNTIMES);
    fs::create_dir_all(runtimes.join("rtx-older"))?;
    fs::write(scene.counter.home.folder.join("sift.toml"), "")?;
    let held = Lock::hold(&scene.counter.home.folder)?;
    scene.run(&routed("rtx", &[PROVIDER_LICENCE]), None);
    assert_eq!(folders(&scene)?.len(), 2);
    drop(held);
    scene.run(&routed("tensorrt", &[ENGINE_LICENCE]), None);
    let routes: Vec<String> =
        folders(&scene)?.iter().filter_map(|name| Some(name.split_once('-')?.0.to_owned())).collect();
    assert_eq!(
        (routes, runtimes.join("rtx-older").try_exists()?),
        (vec!["rtx".to_owned(), "tensorrt".to_owned()], false)
    );
    Ok(())
}

#[test]
fn libraries_that_were_brought_are_used_also_where_an_older_folder_cannot_be_erased() -> Tested {
    let scene = on(LARGE)?;
    fs::create_dir_all(scene.counter.home.folder.join("LOCK"))?;
    let seen = scene.run(&routed("rtx", &[PROVIDER_LICENCE]), None);
    let libraries = at_step(&seen.told, "libraries")?;
    let why = at(&libraries, "/why").as_str().unwrap_or_default().to_owned();
    assert!(why.starts_with("an older folder of libraries could not be erased: "), "{why}");
    assert_eq!((at(&libraries, "/state"), seen.ready), (json!("brought"), Ok(true)));
    assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::Rtx));
    Ok(())
}

#[test]
fn a_model_that_runs_on_a_slower_route_than_the_one_set_is_told_with_the_reason_and_not_called_ready() -> Tested {
    let mut scene = on(LARGE)?;
    scene.loading = |_| {
        let note = Some("set to rtx, runs on cpu: the library is damaged".to_owned());
        let model = ModelStatus::Ready { device: "cpu".to_owned(), note };
        Ok(Reply::Loaded(Models { model, ranker: ModelStatus::Unset }))
    };
    let flags = SetupArguments {
        model: Some(PathBuf::from("tiny-offered")),
        accept: vec![PROVIDER_LICENCE.to_owned(), "MIT".to_owned()],
        ..routed("rtx", &[])
    };
    let seen = scene.run(&flags, Some(""));
    let why = "set to rtx, runs on cpu: the library is damaged";
    let start = json!({"step": "start", "package": "tiny-offered", "device": "cpu", "state": "done", "why": why});
    assert_eq!(at_step(&seen.told, "start")?, start);
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": ["rtx"], "next": null}));
    let advice = "sift is not whole yet: it is set to rtx and runs on cpu, as the line above says why. Mend that and run \
                  `sift setup` again, or stay with what runs: `sift setup --route cpu`\n";
    assert!(seen.said.ends_with(advice), "{}", seen.said);
    Ok(())
}

#[test]
fn a_licence_is_shown_with_its_text_or_its_page_and_nothing_is_set_up() -> Tested {
    let scene = Scene::begin()?;
    let shown = |name: &str, answers| {
        scene.run(&SetupArguments { show_licence: Some(name.to_owned()), ..SetupArguments::default() }, answers)
    };
    let packed = shown("harbour-engine", None);
    let engine = json!({
        "step": "licence", "name": ENGINE_LICENCE, "publisher": "Harbour Works",
        "page": "https://example.org/engine-licence", "package": "https://example.org/wheels/engine.whl",
        "remark": "It lets the software tell its maker what this machine is", "text": ENGINE_TEXT
    });
    assert_eq!((packed.ready, last(&packed.told)?, packed.said), (Ok(true), engine, String::new()));
    let person = shown(ENGINE_LICENCE, Some(""));
    assert_eq!(person.said, format!("{ENGINE_TEXT}\n"));
    let provider = last(&shown(PROVIDER_LICENCE, None).told)?;
    assert_eq!(
        [at(&provider, "/text"), at(&provider, "/page")],
        [json!(null), json!("https://example.org/provider-licence")]
    );
    assert_eq!(at(&last(&shown("MIT", None).told)?, "/publisher"), json!("example-org"));
    assert_eq!(folders(&scene)?, Vec::<String>::new());
    assert!(!scene.counter.home.folder.join("sift.toml").try_exists()?);
    let unknown = refusal(shown("GPL-3.0", None).ready);
    assert!(unknown.starts_with("nothing that sift downloads has the licence `GPL-3.0`"), "{unknown}");
    Ok(())
}

#[test]
fn a_licence_that_cannot_be_fetched_is_said_and_asked_again() -> Tested {
    let mut scene = on(LARGE)?;
    scene.serving = |_, _| Ok(Arrival { answered: Served::Refused(503), body: Box::new(io::empty()) });
    let seen = scene.run(&routed("tensorrt", &[]), Some("show\nno\n"));
    assert!(seen.said.contains("  the server answered 503 for `licences/engine.txt`"), "{}", seen.said);
    assert_eq!((seen.said.matches("Accept the licence Harbour-Engine?").count(), seen.ready), (2, Ok(true)));
    let provider = scene.run(&routed("rtx", &[]), Some("s\nn\n"));
    assert!(provider.said.contains("  Its text is the page https://example.org/provider-licence"), "{}", provider.said);
    Ok(())
}
