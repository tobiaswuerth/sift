use std::fs;
use std::path::PathBuf;

use serde_json::{Value, from_str, json};
use sift_cli::models::{Chosen, choose};
use sift_engine::config::{AgentNamed, Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_testkit::tiny::TinyModel;

use crate::named::{Counter, OFFERED_NAME};
use crate::rig::{Tested, at};

const AGENT: &str = "tok@models.example.org:7000";

fn chosen(counter: &Counter, choice: Chosen) -> Result<String, Fault> {
    choose(&counter.home, choice, counter.entries())
}

fn named(kind: Purpose) -> Chosen {
    Chosen { kind, package: Some(PathBuf::from(OFFERED_NAME)) }
}

fn served_far(counter: &Counter) -> Result<Config, Box<dyn std::error::Error>> {
    let set = Config { agent: Some(AgentNamed::parse(AGENT)?), ..Config::default() };
    counter.home.write(&set)?;
    Ok(set)
}

#[test]
fn a_model_that_is_here_is_chosen_by_its_name_and_the_agent_of_the_home_stays_through_a_clear() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    counter.fetch()?;
    let set = served_far(&counter)?;
    let told: Value = from_str(&chosen(&counter, named(Purpose::Embedding))?)?;
    let place = counter.resting_place();
    assert_eq!(at(&told, "/model"), json!(place.to_string_lossy()));
    assert_eq!(counter.home.read()?, Config { model: ModelChoice::Package(place), ..set.clone() });
    let cleared = Chosen { kind: Purpose::Embedding, package: None };
    let emptied: Value = from_str(&chosen(&counter, cleared)?)?;
    assert_eq!(
        (emptied, counter.home.read()?),
        (json!({"model": null}), Config { model: ModelChoice::Without, ..set })
    );
    Ok(())
}

#[test]
fn a_ranker_that_is_here_is_chosen_by_its_name_and_kept_beside_the_model() -> Tested {
    let counter = Counter::holding(TinyModel::Ranker, Purpose::Ranking)?;
    counter.fetch()?;
    let told: Value = from_str(&chosen(&counter, named(Purpose::Ranking))?)?;
    let place = counter.resting_place();
    assert_eq!(told, json!({"ranker": place.to_string_lossy()}));
    assert_eq!(counter.home.read()?, Config { ranker: ModelChoice::Package(place), ..Config::default() });
    Ok(())
}

#[test]
fn a_model_of_which_only_the_recipe_and_the_tokenizer_are_here_is_chosen_for_another_machines_agent_alone() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    counter.fetch()?;
    let place = counter.resting_place();
    let words: Vec<&str> = counter.depot.entry().words().map(|pin| pin.name).collect();
    for pin in counter.depot.entry().files.iter().filter(|pin| !words.contains(&pin.name)) {
        fs::remove_file(place.join(pin.name))?;
    }
    served_far(&counter)?;
    chosen(&counter, named(Purpose::Embedding))?;
    assert_eq!(counter.home.read()?.model, ModelChoice::Package(place));
    counter.home.write(&Config::default())?;
    let refused = chosen(&counter, named(Purpose::Embedding)).err().ok_or("a refusal")?.to_string();
    assert!(refused.starts_with("`tiny-offered` is not here"), "{refused}");
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_refused_before_the_package_is_looked_up() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    std::fs::create_dir_all(&counter.home.folder)?;
    std::fs::write(counter.home.folder.join("letter.txt"), "a letter")?;
    let refused = chosen(&counter, named(Purpose::Embedding));
    let folder = counter.home.folder.display();
    let said =
        format!("{folder} holds `letter.txt` but no sift.toml, so it is no sift 4 home: give an empty or new folder");
    assert_eq!(refused, Err(Fault::Refused(said)));
    Ok(())
}

#[test]
fn a_package_that_is_not_here_is_refused_with_how_setup_brings_it() -> Tested {
    for (model, kind, section) in
        [(TinyModel::Qwen3, Purpose::Embedding, "model"), (TinyModel::Ranker, Purpose::Ranking, "ranker")]
    {
        let counter = Counter::holding(model, kind)?;
        let said = format!(
            "`tiny-offered` is not here, and only `sift setup` downloads: it brings the 0.1 GB where the settings name \
             no other `package` under `[{section}]`"
        );
        assert_eq!(chosen(&counter, named(kind)), Err(Fault::Refused(said)));
        assert_eq!((counter.home.read()?, counter.depot.asked()), (Config::default(), Vec::new()));
        assert!(!fs::exists(&counter.home.folder)?);
    }
    Ok(())
}
