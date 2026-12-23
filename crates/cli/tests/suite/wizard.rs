use std::fs;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

use serde_json::{Value, from_str, json};
use sift_cli::arguments::{Caution, SetupArguments};
use sift_encode::worker::WorkerDevice;
use sift_engine::config::{Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_fetch::transport::{Arrival, Served, Transport as _};
use sift_testkit::depot::Depot;
use sift_testkit::golden::assert_golden;

use crate::named::{OFFERED_NAME, Serving};
use crate::rig::{Tested, at, text};
use crate::scene::{LICENCE, Scene, accepted, last, states};

#[test]
fn a_person_who_takes_every_default_gets_a_folder_a_model_and_a_sift_that_is_ready() -> Tested {
    let scene = Scene::begin()?;
    let seen = scene.run(&SetupArguments::default(), Some("NOTES\n\n\n\n\n\nyes\n"));
    assert_eq!(seen.ready, Ok(true));
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "setup-questions.txt", &seen.said);
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "setup-lines.txt", &seen.told);
    assert_eq!(scene.counter.home.read()?, Config { ranker: ModelChoice::Without, ..scene.whole() });
    assert_eq!(seen.synced, [["harbor-notes".to_owned()]]);
    Ok(())
}

#[test]
fn a_wrong_answer_is_asked_again_with_the_reason() -> Tested {
    let scene = Scene::begin()?;
    let answers = "no-such-folder\nNOTES\nHarbor\nharbor-notes\nNOTES\nharbor-notes\n\nfast\ncpu\nno-such-package\n\
                   none\nno-such-package\nnone\n";
    let seen = scene.run(&SetupArguments::default(), Some(answers));
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    for reason in [
        "no-such-folder is missing",
        "`Harbor` cannot name a collection",
        "`fast` is no route: give auto, gpu or cpu",
        "sift provides no embedding package named `no-such-package`",
        "sift provides no ranking package named `no-such-package`",
    ] {
        assert!(seen.said.contains(reason), "{reason}: {}", seen.said);
    }
    assert_eq!(
        scene.counter.home.read()?,
        Config {
            model: ModelChoice::Without,
            ranker: ModelChoice::Without,
            device: Some(WorkerDevice::Cpu),
            ..scene.kept()
        }
    );
    Ok(())
}

#[test]
fn an_answer_to_a_licence_that_is_neither_yes_nor_no_is_asked_again_and_enter_declines() -> Tested {
    let scene = Scene::begin()?;
    let seen = scene.run(&SetupArguments::default(), Some("NOTES\n\n\n\n\n\nmaybe\n\n"));
    assert!(seen.said.contains("Write yes or no."), "{}", seen.said);
    let undecided = Config { ranker: ModelChoice::Without, ..scene.kept() };
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(false), undecided));
    let wanted = [
        json!(["collection", "added"]),
        json!(["route", "set"]),
        json!(["download", "declined"]),
        json!(["model", "kept"]),
        json!(["ranker", "set"]),
        json!(["sync", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!(states(&seen.told)?, wanted);
    let next = "sift setup --model tiny-offered --accept MIT";
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": [OFFERED_NAME], "next": next}));
    assert!(seen.said.ends_with(&format!("sift is not whole yet; this finishes it: `{next}`\n")), "{}", seen.said);
    assert_eq!(scene.counter.dials.get(), 0);
    Ok(())
}

#[test]
fn an_input_that_ends_before_the_last_answer_changes_nothing() -> Tested {
    let scene = Scene::begin()?;
    let answers = ["NOTES\n", "\n", "\n", "\n", "\n", "\n"];
    for given in 0..=answers.len() {
        let heard: String = answers.iter().take(given).copied().collect();
        let seen = scene.run(&SetupArguments::default(), Some(&heard));
        let said = "the input ended before every question was answered, and nothing was changed: run `sift setup` again, \
                    or give the answers as flags, which `sift setup --help` lists";
        assert_eq!(seen.ready, Err(Fault::Refused(said.to_owned())), "{given}");
        assert_eq!((seen.told, seen.synced), (String::new(), Vec::<Vec<String>>::new()), "{given}");
        assert!(!scene.counter.home.folder.try_exists()?, "{given}");
    }
    assert_eq!(scene.counter.dials.get(), 0);
    Ok(())
}

#[test]
fn only_what_no_flag_answers_is_asked() -> Tested {
    let scene = Scene::begin()?;
    let flags = SetupArguments { ranker: Some(PathBuf::from("none")), ..accepted(OFFERED_NAME) };
    let seen = scene.run(&flags, Some("NOTES\n\n\n\n"));
    let wanted = Config { ranker: ModelChoice::Without, ..scene.whole() };
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), wanted));
    for silent in ["The model", "Accept the licence"] {
        assert!(!seen.said.contains(silent), "{silent}: {}", seen.said);
    }
    Ok(())
}

#[test]
fn a_person_who_runs_it_again_and_takes_every_default_changes_nothing() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&SetupArguments::default(), Some("NOTES\n\n\n\n\n\nyes\n"));
    let (asked, before) = (scene.counter.depot.asked(), scene.counter.home.read()?);
    let seen = scene.run(&SetupArguments::default(), Some("\n\n\n\n"));
    assert!(seen.said.contains("harbor-notes: NOTES (kept)"), "{}", seen.said);
    let wanted = [
        json!(["collection", "kept"]),
        json!(["route", "kept"]),
        json!(["model", "kept"]),
        json!(["ranker", "kept"]),
        json!(["sync", "done"]),
        json!(["start", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!((seen.ready, states(&seen.told)?), (Ok(true), wanted.to_vec()));
    assert_eq!((scene.counter.depot.asked(), scene.counter.home.read()?), (asked, before));
    assert_eq!(scene.counter.dials.get(), 1);
    Ok(())
}

#[test]
fn a_package_that_is_here_is_trusted_by_its_name_and_read_whole_and_brought_anew_on_request() -> Tested {
    let scene = Scene::begin()?;
    let flags = accepted(OFFERED_NAME);
    let first = scene.run(&SetupArguments { defaults: true, ..flags.clone() }, None);
    assert_eq!((first.ready, scene.counter.dials.get()), (Ok(true), 1));
    let pin = scene.counter.depot.entry().files.iter().find(|pin| pin.name.contains("onnx")).ok_or("a graph")?;
    let altered = scene.counter.resting_place().join(pin.name);
    let whole = fs::read(&altered)?;
    let mut bytes = whole.clone();
    *bytes.last_mut().ok_or("an empty file")? ^= 1;
    fs::write(&altered, &bytes)?;
    let trusting = scene.run(&flags, None);
    assert_eq!((trusting.ready, scene.counter.dials.get()), (Ok(true), 1));
    let checking = SetupArguments { caution: Caution { check: false, verify: true }, ..SetupArguments::default() };
    let judged = scene.run(&checking, None);
    assert_eq!((judged.ready, at(&last(&judged.told)?, "/missing")), (Ok(false), json!([OFFERED_NAME])));
    assert_eq!((scene.counter.dials.get(), fs::read(&altered)?), (1, bytes));
    let told = scene.run(&SetupArguments { accept: vec![LICENCE.to_owned()], ..checking }, None);
    assert_eq!((told.ready, scene.counter.dials.get()), (Ok(true), 2));
    let wanted = [
        json!(["route", "kept"]),
        json!(["download", "brought"]),
        json!(["model", "kept"]),
        json!(["ranker", "kept"]),
        json!(["start", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!(states(&told.told)?, wanted);
    assert_eq!(fs::read(&altered)?, whole);
    Ok(())
}

struct Silence;

impl Read for Silence {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn served(body: impl Read + Send + 'static) -> Arrival {
    Arrival { answered: Served::Whole, body: Box::new(body) }
}

fn turned(answered: Served) -> Arrival {
    Arrival { answered, body: Box::new(io::empty()) }
}

#[test]
fn a_download_that_fails_is_told_with_its_reason_and_the_next_call_brings_it() -> Tested {
    let mut scene = Scene::begin()?;
    let failing: [(Serving, &str); 5] = [
        (|_, _| Ok(served(io::empty())), "the connection ended after 0 of "),
        (|_, _| Ok(served(Silence)), "the server sent nothing of `"),
        (
            |_, asked| {
                let length = usize::try_from(asked.length).unwrap_or_default();
                Ok(served(Cursor::new(vec![0; length.saturating_add(1)])))
            },
            "the server sent more than the ",
        ),
        (|_, _| Ok(turned(Served::Moved("http://mirror.example.org/a".to_owned()))), "was sent on to `http://mirror"),
        (|_, _| Ok(turned(Served::Refused(404))), "the server answered 404 for `"),
    ];
    let folder = format!("harbor-notes={}", text(&scene.notes()));
    let flags = SetupArguments { collections: vec![folder], defaults: true, ..accepted(OFFERED_NAME) };
    for (serving, reason) in failing {
        scene.serving = serving;
        let seen = scene.run(&flags, None);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(false), scene.kept()), "{reason}");
        let failed = seen.told.lines().find(|line| line.contains("\"download\"")).unwrap_or_default();
        let failed: Value = from_str(failed)?;
        assert_eq!(at(&failed, "/state"), json!("failed"));
        assert!(at(&failed, "/why").as_str().is_some_and(|why| why.contains(reason)), "{reason}: {failed}");
        assert_eq!(at(&last(&seen.told)?, "/missing"), json!([OFFERED_NAME]), "{reason}");
        assert!(!scene.counter.resting_place().try_exists()?, "{reason}");
    }
    scene.serving = Depot::ask;
    let seen = scene.run(&accepted(OFFERED_NAME), None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    Ok(())
}
