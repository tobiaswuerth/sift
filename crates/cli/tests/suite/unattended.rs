use std::fs;
use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::path::PathBuf;

use serde_json::{Value, from_str, json};
use sift_cli::arguments::{Caution, SetupArguments};
use sift_cli::named::Offering;
use sift_cli::setup::{Console, Surroundings, setup};
use sift_core::num::{far, wide};
use sift_engine::call::Call;
use sift_engine::config::{Config, ModelChoice, Origin, Remote, Secret};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{Reply, Synced};
use sift_fetch::progress::Silent;
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at, text};
use crate::scene::{Answering, Scene, accepted, at_step, first_flags, last, states, wished};
use crate::wheels::{TABLES, gpu};

#[test]
fn a_sync_that_fails_is_told_and_named_as_what_is_left_to_do() -> Tested {
    let failing: [(Answering, &str); 3] = [
        (|_| Err(Fault::Failed("the engine was stopped".to_owned())), "the engine was stopped"),
        (|names| Ok(Reply::Synced(vec![Synced::failed(&names.concat(), "the disk is full")])), "the disk is full"),
        (|_| Ok(Reply::Stopping), "the engine answered a sync with Stopping"),
    ];
    for (answering, why) in failing {
        let mut scene = Scene::begin()?;
        scene.answering = answering;
        let seen = scene.run(&first_flags(&scene), None);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(false), scene.whole()), "{why}");
        let sync = at_step(&seen.told, "sync")?;
        assert_eq!((at(&sync, "/state"), at(&sync, "/why")), (json!("failed"), json!(why)));
        let next = json!({"step": "ready", "ready": false, "missing": [], "next": "sift sync"});
        assert_eq!(last(&seen.told)?, next);
    }
    Ok(())
}

#[test]
fn a_ranking_model_is_brought_and_set_and_needs_no_sync() -> Tested {
    let scene = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let ranker = SetupArguments { model: None, ranker: Some(PathBuf::from(OFFERED_NAME)), ..accepted("none") };
    let seen = scene.run(&SetupArguments { defaults: true, ..ranker }, None);
    let place = scene.counter.resting_place();
    let wanted = Config { ranker: ModelChoice::Package(place), route: Some(ModelRoute::Cpu), ..Config::default() };
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), wanted));
    assert_eq!(seen.synced, Vec::<Vec<String>>::new());
    assert_eq!(at_step(&seen.told, "ranker")?, json!({"step": "ranker", "package": OFFERED_NAME, "state": "set"}));
    Ok(())
}

#[test]
fn a_changed_model_syncs_every_folder_of_this_home_and_no_remote_collection() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&SetupArguments { model: Some(PathBuf::from("none")), ..first_flags(&scene) }, None);
    let remote = Remote {
        address: "search.example.org:7000".to_owned(),
        token: Secret::new("tok"),
        collection: "laws".to_owned(),
        certificate: None,
    };
    let mut config = scene.counter.home.read()?;
    config.collections.insert("laws".to_owned(), Origin::Remote(remote));
    scene.counter.home.write(&config)?;
    let seen = scene.run(&accepted(OFFERED_NAME), None);
    assert_eq!((seen.ready, seen.synced), (Ok(true), vec![vec!["harbor-notes".to_owned()]]));
    let laws = json!({
        "step": "collection", "name": "laws", "source": "laws at search.example.org:7000", "state": "kept"
    });
    assert!(seen.told.lines().any(|line| from_str::<Value>(line).is_ok_and(|told| told == laws)), "{}", seen.told);
    let folder = format!("laws={}", text(&scene.notes()));
    let refused = scene.run(&SetupArguments { collections: vec![folder], ..SetupArguments::default() }, None).ready;
    assert!(matches!(&refused, Err(Fault::Refused(said)) if said.contains("holds another folder")), "{refused:?}");
    Ok(())
}

#[test]
fn a_licence_is_accepted_in_any_case_and_one_that_no_package_has_is_refused_before_anything_changes() -> Tested {
    let scene = Scene::begin()?;
    let flags = first_flags(&scene);
    let unknown = SetupArguments { accept: vec!["MIT".to_owned(), "GPL-3.0".to_owned()], ..flags.clone() };
    let said =
        "nothing that sift downloads has the licence `GPL-3.0`: give one of Harbour-Engine, Harbour-Provider, MIT"
            .to_owned();
    assert_eq!(scene.run(&unknown, None).ready, Err(Fault::Refused(said)));
    assert!(!scene.counter.home.folder.try_exists()?);
    let small = SetupArguments { accept: vec!["mit".to_owned()], ..flags };
    assert_eq!((scene.run(&small, None).ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    Ok(())
}

#[test]
fn a_model_folder_is_set_kept_and_cleared() -> Tested {
    let scene = Scene::begin()?;
    let folder = packaged(&scene.folder.path().join("own"), TinyModel::Qwen3Mha)?;
    let shown = text(&folder);
    let states_of = |flags: &SetupArguments| {
        let seen = scene.run(flags, None);
        at_step(&seen.told, "model")
    };
    let told = |package: Value, state: &str| json!({"step": "model", "package": package, "state": state});
    let first = SetupArguments { defaults: true, ..wished(&shown) };
    assert_eq!(states_of(&first)?, told(json!(shown), "set"));
    assert_eq!(states_of(&wished(&shown))?, told(json!(shown), "kept"));
    assert_eq!(states_of(&SetupArguments::default())?, told(json!(shown), "kept"));
    assert_eq!(states_of(&wished("none"))?, told(Value::Null, "set"));
    assert_eq!(scene.counter.home.read()?.model, ModelChoice::Without);
    Ok(())
}

#[test]
fn a_check_names_what_would_be_downloaded_and_changes_nothing() -> Tested {
    let scene = Scene::begin()?;
    let checking = Caution { check: true, verify: false };
    let seen = scene.run(&SetupArguments { caution: checking, ..SetupArguments::default() }, Some("NOTES\n\n\n\n\n\n"));
    let wanted = [
        json!(["collection", "wanted"]),
        json!(["route", "wanted"]),
        json!(["download", "wanted"]),
        json!(["model", "wanted"]),
        json!(["ranker", "wanted"]),
        json!(["sync", "wanted"]),
        json!(["start", "wanted"]),
        json!(["ready", null]),
    ];
    assert_eq!((seen.ready, states(&seen.told)?), (Ok(false), wanted.to_vec()));
    let ended = "Nothing was changed: this is what setup would do without --check\n";
    assert!(seen.said.ends_with(ended) && !seen.said.contains("Accept"), "{}", seen.said);
    assert!(!scene.counter.home.folder.try_exists()?);
    assert_eq!((scene.counter.dials.get(), seen.synced), (0, Vec::new()));
    Ok(())
}

#[test]
fn a_collection_given_twice_and_a_folder_around_the_home_are_refused_before_anything_changes() -> Tested {
    let scene = Scene::begin()?;
    let around = scene.counter.home.folder.parent().ok_or("a home without a parent")?;
    let (notes, around) = (text(&scene.notes()), text(around));
    let refusals = [
        (vec![format!("notes={notes}"), format!("notes={notes}")], "the collection `notes` is given twice"),
        (vec![format!("all={around}")], "overlaps sift's own folder"),
    ];
    for (collections, reason) in refusals {
        let refused = scene.run(&SetupArguments { collections, defaults: true, ..wished("none") }, None).ready;
        assert!(matches!(&refused, Err(fault) if fault.to_string().contains(reason)), "{reason}: {refused:?}");
        assert!(!scene.counter.home.folder.try_exists()?, "{reason}");
    }
    Ok(())
}

#[test]
fn a_folder_whose_name_holds_no_letter_is_offered_the_name_documents() -> Tested {
    let scene = Scene::begin()?;
    let folder = scene.folder.path().join("---");
    fs::create_dir(&folder)?;
    let answers = format!("{}\n\n\nnone\nnone\n", text(&folder));
    let seen = scene.run(&SetupArguments::default(), Some(&answers));
    assert_eq!((seen.ready, seen.synced), (Ok(true), vec![vec!["documents".to_owned()]]));
    Ok(())
}

struct Broken;

impl Read for Broken {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

impl Write for Broken {
    fn write(&mut self, _from: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn heard(scene: &Scene, input: &mut dyn BufRead, said: &mut dyn Write) -> Result<bool, Fault> {
    let dial = || Ok(scene.counter.dialled(scene.serving));
    let offering = Offering { entries: scene.counter.entries(), libraries: TABLES, dial: &dial, onlooker: &mut Silent };
    let probe = &|| scene.gpu.clone();
    let console = Console { input, said, told: &mut Vec::new(), attended: true, invoked: "sift" };
    let asking = &mut |call: &Call| scene.asked(call);
    setup(&mut Surroundings { home: &scene.counter.home, offering, probe, console, asking }, &SetupArguments::default())
}

#[test]
fn an_answer_that_cannot_be_read_and_a_question_that_cannot_be_written_end_the_setup() -> Tested {
    let scene = Scene::begin()?;
    let unread = heard(&scene, &mut BufReader::new(Broken), &mut Vec::new());
    assert!(matches!(&unread, Err(Fault::Refused(why)) if why.starts_with("the answer could not be read")));
    let long = heard(&scene, &mut Cursor::new("a".repeat(5000)), &mut Vec::new());
    let said = "the answer could not be read, and nothing was changed: it is longer than 4096 bytes".to_owned();
    assert_eq!(long, Err(Fault::Refused(said)));
    let mute = heard(&scene, &mut Cursor::new("\n"), &mut Broken);
    assert!(matches!(&mute, Err(Fault::Failed(why)) if why.starts_with("what setup has to say could not be written")));
    Ok(())
}

struct Closing {
    lines: usize,
}

impl Write for Closing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let ended = String::from_utf8_lossy(buf).matches('\n').count();
        self.lines = self.lines.checked_sub(ended).ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_output_that_closes_after_any_line_ends_the_setup_with_the_reason() -> Tested {
    let scene = Scene::begin()?;
    let dial = || Ok(scene.counter.dialled(scene.serving));
    let answers = scene.script("NOTES\n\n\n\n\nyes\n");
    let whole = scene.run(&SetupArguments::default(), Some(&answers));
    let ends = [whole.said.matches('\n').count(), whole.told.matches('\n').count()];
    assert_eq!(ends, [12, 8]);
    for [said, told] in (0..12).map(|lines| [lines, 8]).chain((0..8).map(|lines| [12, lines])) {
        let home = Home { folder: scene.folder.path().join(format!("{said}-{told}")), ..scene.counter.home.clone() };
        let console = Console {
            input: &mut Cursor::new(&answers),
            said: &mut Closing { lines: said },
            told: &mut Closing { lines: told },
            attended: true,
            invoked: "sift",
        };
        let offering =
            Offering { entries: scene.counter.entries(), libraries: TABLES, dial: &dial, onlooker: &mut Silent };
        let probe = &|| scene.gpu.clone();
        let asking = &mut |call: &Call| scene.asked(call);
        let around = &mut Surroundings { home: &home, offering, probe, console, asking };
        let ended = setup(around, &SetupArguments::default());
        let why = "what setup has to say could not be written";
        assert!(matches!(&ended, Err(Fault::Failed(reason)) if reason.starts_with(why)), "{said} {told}: {ended:?}");
    }
    Ok(())
}

#[test]
fn answers_drawn_at_random_are_taken_or_refused_and_a_check_never_changes_anything() -> Tested {
    let mut scene = Scene::begin()?;
    scene.gpu = Ok(gpu(24, "sm89"));
    let mut seeded = Seeded::new(500);
    let notes = text(&scene.notes());
    let words =
        ["", "NOTES", &notes, "none", "rtx", "cpu", "yes", "no", "show", "..", "a=b", "\u{0}", "\"", OFFERED_NAME, "ß"];
    let checking = SetupArguments { caution: Caution { check: true, verify: false }, ..SetupArguments::default() };
    for round in 0..200 {
        let lines = seeded.below(16);
        let mut answers = String::new();
        for _ in 0..lines {
            answers.push_str(words.get(far(seeded.below(wide(words.len())))).copied().unwrap_or_default());
            answers.push('\n');
        }
        let ready = scene.run(&checking, Some(&answers)).ready;
        assert!(matches!(ready, Ok(false) | Err(Fault::Refused(_))), "{round}: {ready:?} to {answers:?}");
        assert!(!scene.counter.home.folder.try_exists()?, "{round}: {answers:?}");
    }
    assert_eq!(scene.counter.dials.get(), 0);
    Ok(())
}
