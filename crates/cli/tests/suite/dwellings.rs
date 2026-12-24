use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_engine::fault::Fault;
use sift_fetch::transport::{Arrival, Served};
use sift_testkit::homes;

use crate::rig::{Sandbox, Tested, at, command, json as shown, quiet, refused, sandbox, text};
use crate::scene::{Scene, at_step, checking, defaults, last, on};
use crate::wheels::gpu;

const NOTE: &str = "home.txt";
const ROOMIER: &str = "make room there, or have sift keep its data on another disk: name a folder there with `--data`, or, \
                       where `--home` or the environment named this one, with that";

fn placed(place: &Path) -> SetupArguments {
    SetupArguments { data: Some(place.to_owned()), ..defaults() }
}

fn noted(scene: &Scene) -> Option<PathBuf> {
    fs::read_to_string(scene.counter.home.folder.join(NOTE)).ok().map(PathBuf::from)
}

#[test]
fn a_folder_given_for_the_data_is_noted_in_the_usual_place_until_the_usual_place_is_given_again() -> Tested {
    let mut scene = Scene::begin()?;
    let place = scene.place("data");
    let first = scene.run(&placed(&place), None);
    let named = place.to_string_lossy().replace(&*scene.folder.path().to_string_lossy(), "PLACE");
    assert_eq!(at_step(&first.told, "home")?, json!({"step": "home", "folder": named, "state": "set"}));
    assert_eq!((first.ready, noted(&scene)), (Ok(true), Some(place.clone())));
    assert!(place.join("sift.toml").is_file() && !scene.counter.home.folder.join("sift.toml").exists());
    scene.noted = Ok(Some(place.clone()));
    for flags in [defaults(), placed(&place)] {
        let again = scene.run(&flags, None);
        assert_eq!((again.ready, at(&at_step(&again.told, "home")?, "/state")), (Ok(true), json!("kept")));
    }
    let usual = scene.counter.home.folder.clone();
    let back = scene.run(&placed(&usual), None);
    assert_eq!((back.ready, at(&at_step(&back.told, "home")?, "/state")), (Ok(true), json!("set")));
    assert_eq!((noted(&scene), usual.join("sift.toml").is_file()), (None, true));
    Ok(())
}

#[test]
fn a_person_is_proposed_the_folder_in_use_and_may_give_another() -> Tested {
    let mut scene = Scene::begin()?;
    let (first, second) = (scene.place("first data"), scene.place("second"));
    let quoted = format!("\"{}\"\n", text(&first));
    assert_eq!(scene.run(&SetupArguments::default(), Some(&quoted)).ready, Ok(true));
    assert_eq!(noted(&scene), Some(first.clone()));
    scene.noted = Ok(Some(first.clone()));
    let kept = scene.run(&SetupArguments::default(), Some("\n"));
    assert!(kept.said.contains("  The folder [PLACE"), "{}", kept.said);
    assert_eq!((kept.ready, noted(&scene)), (Ok(true), Some(first)));
    let moved = scene.run(&SetupArguments::default(), Some(&format!("{}\n", text(&second))));
    assert_eq!((moved.ready, noted(&scene)), (Ok(true), Some(second)));
    Ok(())
}

#[test]
fn a_home_named_for_one_call_is_never_noted_and_is_not_named_twice() -> Tested {
    let mut scene = Scene::begin()?;
    let place = scene.place("once");
    scene.named = Some(place.clone());
    assert_eq!(scene.run(&on(Hardware::Cpu), Some("")).ready, Ok(true));
    assert!(place.join("sift.toml").is_file() && !scene.counter.home.folder.exists());
    let twice = format!(
        "--data says where sift keeps its data from now on, and --home or {} names the folder of this call: give one of \
         the two",
        homes::HOME_VARIABLE
    );
    assert_eq!(scene.run(&placed(&place), None).ready, Err(Fault::Refused(twice)));
    Ok(())
}

#[test]
fn a_noted_folder_that_is_gone_stops_an_agent_and_a_person_gives_another() -> Tested {
    let mut scene = Scene::begin()?;
    let gone = Fault::Refused("sift keeps its data in a folder that is not there".to_owned());
    scene.noted = Err(gone.clone());
    assert_eq!(scene.run(&defaults(), None).ready, Err(gone));
    let place = scene.place("data");
    assert_eq!(scene.run(&placed(&place), None).ready, Ok(true));
    let asked = scene.run(&SetupArguments::default(), Some("\n"));
    assert!(asked.said.contains("sift keeps its data in a folder that is not there\n"), "{}", asked.said);
    assert_eq!((asked.ready, noted(&scene)), (Ok(true), None));
    Ok(())
}

#[test]
fn a_folder_that_cannot_hold_the_data_is_refused_before_anything_changes() -> Tested {
    let mut scene = Scene::begin()?;
    let unexpanded = "`~` stands for your own folder in a shell alone: write the folder out";
    assert_eq!(scene.run(&placed(Path::new("~/sift")), None).ready, Err(Fault::Refused(unexpanded.to_owned())));
    let place = scene.place("data");
    let planned = scene.run(&checking(placed(&place)), None).told;
    let steps = planned.lines().map(serde_json::from_str).collect::<Result<Vec<Value>, _>>()?;
    let sized = |step: &Value| ["/bytes", "/disk"].map(|size| step.pointer(size).and_then(Value::as_u64));
    let needed: u64 = steps.iter().flat_map(sized).flatten().sum();
    scene.free = needed.saturating_sub(1);
    let looked = scene.run(&checking(placed(&place)), None);
    assert!(looked.said.contains("Setup would stop here: nothing was changed: the disk of PLACE"), "{}", looked.said);
    let full = scene.run(&placed(&place), None);
    let said = format!(
        "nothing was changed: the disk of {} is 0.1 GB short of the 0.1 GB that are still to come: {ROOMIER}",
        place.display()
    );
    assert_eq!((full.ready, full.told), (Err(Fault::Refused(said)), String::new()));
    assert!(!place.exists() && !scene.counter.home.folder.exists());
    assert_eq!(scene.counter.dials.get(), 0);
    scene.free = needed;
    assert_eq!(scene.run(&placed(&place), None).ready, Ok(true));
    Ok(())
}

#[test]
fn what_an_earlier_setup_left_half_brought_needs_its_room_only_once() -> Tested {
    let mut scene = Scene::begin()?;
    let home = scene.counter.home.folder.clone();
    scene.named = Some(home.clone());
    let planned = scene.run(&checking(defaults()), None).told;
    let entry = scene.counter.depot.entry();
    let largest = entry.files.iter().max_by_key(|pin| pin.length).ok_or("a package without files")?;
    let staged = home.join("packages").join(".staging").join(entry.hash).join(largest.name);
    fs::create_dir_all(staged.parent().ok_or("a folder")?)?;
    fs::write(&staged, scene.counter.depot.bytes(largest.name)?)?;
    fs::write(home.join("sift.toml"), "")?;
    let steps = planned.lines().map(serde_json::from_str).collect::<Result<Vec<Value>, _>>()?;
    let sized = |step: &Value| ["/bytes", "/disk"].map(|size| step.pointer(size).and_then(Value::as_u64));
    let needed = steps.iter().flat_map(sized).flatten().sum::<u64>().saturating_sub(largest.length);
    scene.free = needed.saturating_sub(1);
    let refused = scene.run(&defaults(), None).ready.err().map_or_default(|fault| fault.to_string());
    assert!(refused.ends_with(ROOMIER), "{refused}");
    scene.free = needed;
    assert_eq!(scene.run(&defaults(), None).ready, Ok(true));
    Ok(())
}

#[test]
fn a_noted_folder_holds_its_settings_also_where_nothing_could_be_brought() -> Tested {
    let mut scene = Scene { gpu: Ok(gpu(24, "sm89")), ..Scene::begin()? };
    scene.serving = |_, _| Ok(Arrival { answered: Served::Refused(503), body: Box::new(std::io::empty()) });
    let place = scene.place("data");
    let seen = scene.run(&placed(&place), None);
    assert_eq!((seen.ready, noted(&scene)), (Ok(false), Some(place.clone())), "{}", seen.told);
    assert!(place.join("sift.toml").is_file());
    Ok(())
}

#[test]
fn a_check_of_another_folder_says_so_and_notes_nothing() -> Tested {
    let scene = Scene::begin()?;
    let place = scene.place("data");
    let seen = scene.run(&checking(placed(&place)), None);
    assert_eq!(at(&at_step(&seen.told, "home")?, "/state"), json!("wanted"));
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/ready")), (Ok(false), json!(false)));
    assert!(!place.exists() && !scene.counter.home.folder.exists());
    Ok(())
}

fn called(kit: &Sandbox, words: &[&str]) -> Command {
    let mut call = command(None, words);
    homes::data(&mut call, &kit.root.join("data"));
    call
}

#[test]
fn every_later_call_uses_the_folder_that_setup_noted() -> Tested {
    let kit = sandbox()?;
    let usual = homes::data(&mut called(&kit, &[]), &kit.root.join("data"));
    crate::setup::worded(&kit)?;
    let set = called(&kit, &["setup", "--data", &text(&kit.home), "--device", "cpu"]).output()?;
    assert_eq!(set.status.code(), Some(0), "{set:?}");
    assert_eq!(fs::read_to_string(usual.join(NOTE))?, text(&kit.home));
    let added = shown(&called(&kit, &["add", "notes", &text(&kit.notes)]).output()?)?;
    assert_eq!(at(&added, "/next"), json!("sift sync notes"));
    assert!(fs::read_to_string(kit.home.join("sift.toml"))?.contains("notes"));
    assert!(!usual.join("sift.toml").exists());
    let other = kit.root.join("other");
    let mut elsewhere = called(&kit, &["collections"]);
    let listed = shown(&homes::environment(&mut elsewhere, &other).output()?)?;
    assert_eq!(at(&listed, "/collections"), json!([]));
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_note_that_names_no_folder_is_told_with_what_to_do_and_never_replaced_by_the_usual_place() -> Tested {
    let kit = sandbox()?;
    let usual = homes::data(&mut called(&kit, &[]), &kit.root.join("data"));
    let (place, gone) = (usual.join(NOTE), kit.root.join("gone"));
    fs::create_dir_all(&usual)?;
    let whole = format!(
        "sift: {} should hold the whole path of the folder where sift keeps its data, and does not: name it with `sift \
         setup --data FOLDER`",
        place.display()
    );
    let lost = format!(
        "sift: sift keeps its data in {}, as {} says, and that folder is not there: connect its drive, or name another \
         folder with `sift setup --data FOLDER`",
        gone.display(),
        place.display()
    );
    for (written, said) in [("", &whole), ("data/sift", &whole), (text(&gone).as_str(), &lost)] {
        fs::write(&place, written)?;
        for words in [["status"].as_slice(), &["setup", "--defaults"]] {
            assert_eq!(refused(&called(&kit, words).output()?), (Some(1), said.clone()), "{written:?} {words:?}");
        }
    }
    fs::remove_file(&place)?;
    fs::create_dir(&place)?;
    let (code, said) = refused(&called(&kit, &["status"]).output()?);
    assert!(code == Some(1) && said.starts_with(&format!("sift: {} cannot be read: ", place.display())), "{said}");
    assert!(!usual.join("sift.toml").exists());
    Ok(())
}
