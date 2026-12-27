use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, from_str, json};
use sift_cli::arguments::Elsewhere;
use sift_cli::models::{Chosen, choose};
use sift_engine::config::{Config, ModelChoice, WorkerAt};
use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_testkit::tiny::TinyModel;
use sift_testkit::vouched::papers_in;

use crate::named::{Counter, OFFERED_NAME};
use crate::rig::{Tested, at};

const WORKER: &str = "tok@models.example.org:7000";

fn chosen(counter: &Counter, choice: Chosen) -> Result<String, Fault> {
    choose(&counter.home, choice, counter.entries())
}

fn named(kind: Purpose, worker: Option<&str>) -> Chosen {
    let elsewhere = Elsewhere { worker: worker.map(str::to_owned), certificate: None };
    Chosen { kind, package: Some(PathBuf::from(OFFERED_NAME)), elsewhere }
}

#[test]
fn a_model_that_is_here_is_chosen_by_its_name_and_kept_with_its_worker_until_it_is_cleared() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    counter.fetch()?;
    let folder = tempfile::tempdir()?;
    let certificate = papers_in(folder.path())?.certificate;
    let elsewhere = Elsewhere { worker: Some(WORKER.to_owned()), certificate: Some(certificate.clone()) };
    let told: Value = from_str(&chosen(&counter, Chosen { elsewhere, ..named(Purpose::Embedding, None) })?)?;
    let place = counter.resting_place();
    assert_eq!(at(&told, "/model"), json!(place.to_string_lossy()));
    assert_eq!(at(&told, "/worker"), json!("models.example.org:7000"));
    let (worker, worker_certificate) = (Some(WorkerAt::parse(WORKER)?), Some(certificate));
    let kept = Config { model: ModelChoice::Package(place), worker, worker_certificate, ..Config::default() };
    assert_eq!(counter.home.read()?, kept);
    let cleared = Chosen { kind: Purpose::Embedding, package: None, elsewhere: Elsewhere::default() };
    let emptied: Value = from_str(&chosen(&counter, cleared)?)?;
    assert_eq!(
        (emptied, counter.home.read()?),
        (json!({"model": null}), Config { model: ModelChoice::Without, ..Config::default() })
    );
    Ok(())
}

#[test]
fn a_ranker_that_is_here_is_chosen_by_its_name_and_kept_beside_the_model() -> Tested {
    let counter = Counter::holding(TinyModel::Ranker, Purpose::Ranking)?;
    counter.fetch()?;
    let told: Value = from_str(&chosen(&counter, named(Purpose::Ranking, None))?)?;
    let place = counter.resting_place();
    assert_eq!(told, json!({"ranker": place.to_string_lossy(), "worker": null}));
    assert_eq!(counter.home.read()?, Config { ranker: ModelChoice::Package(place), ..Config::default() });
    Ok(())
}

#[test]
fn a_model_of_which_only_the_recipe_and_the_tokenizer_are_here_is_chosen_with_a_worker_alone() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    counter.fetch()?;
    let place = counter.resting_place();
    let words: Vec<&str> = counter.depot.entry().words().map(|pin| pin.name).collect();
    for pin in counter.depot.entry().files.iter().filter(|pin| !words.contains(&pin.name)) {
        fs::remove_file(place.join(pin.name))?;
    }
    chosen(&counter, named(Purpose::Embedding, Some(WORKER)))?;
    assert_eq!(counter.home.read()?.model, ModelChoice::Package(place));
    let refused = chosen(&counter, named(Purpose::Embedding, None)).err().ok_or("a refusal")?.to_string();
    assert!(refused.starts_with("`tiny-offered` is not here"), "{refused}");
    Ok(())
}

#[test]
fn a_worker_that_is_written_wrong_is_refused_before_the_package_is_looked_up() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    for kind in [Purpose::Embedding, Purpose::Ranking] {
        let refused = chosen(&counter, named(kind, Some("models.example.org:7000")));
        let said = "`models.example.org:7000` names no worker: write it as token@host:port".to_owned();
        assert_eq!(refused, Err(Fault::Refused(said)));
    }
    assert_eq!(counter.home.read()?, Config::default());
    Ok(())
}

#[test]
fn a_workers_certificate_is_kept_with_its_whole_path_and_refused_where_it_vouches_for_nothing() -> Tested {
    let counter = Counter::holding(TinyModel::Ranker, Purpose::Ranking)?;
    let folder = tempfile::tempdir()?;
    let (sound, empty) = (papers_in(folder.path())?.certificate, folder.path().join("empty.pem"));
    fs::write(&empty, "no certificate")?;
    let ranked = |certificate: &Path| {
        let elsewhere = Elsewhere { worker: Some(WORKER.to_owned()), certificate: Some(certificate.to_owned()) };
        chosen(&counter, Chosen { elsewhere, ..named(Purpose::Ranking, None) })
    };
    for (file, lack) in [(&empty, "holds no certificate in PEM"), (&folder.path().join("gone.pem"), "gone.pem")] {
        let refused = ranked(file).err().ok_or("a refusal")?.to_string();
        assert!(refused.starts_with("`--certificate`: ") && refused.contains(lack), "{refused}");
    }
    counter.fetch()?;
    ranked(&sound)?;
    assert_eq!(counter.home.read()?.ranker_certificate, Some(sound));
    let beside = std::env::current_dir()?.join("nowhere.pem");
    let refused = ranked(Path::new("nowhere.pem")).err().ok_or("a refusal")?.to_string();
    assert!(refused.contains(&beside.display().to_string()), "{refused}");
    chosen(&counter, named(Purpose::Ranking, None))?;
    let kept = counter.home.read()?;
    assert_eq!((kept.ranker_worker, kept.ranker_certificate), (None, None));
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_refused_before_the_package_is_looked_up() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    std::fs::create_dir_all(&counter.home.folder)?;
    std::fs::write(counter.home.folder.join("letter.txt"), "a letter")?;
    let refused = chosen(&counter, named(Purpose::Embedding, None));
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
        assert_eq!(chosen(&counter, named(kind, None)), Err(Fault::Refused(said)));
        assert_eq!((counter.home.read()?, counter.depot.asked()), (Config::default(), Vec::new()));
        assert!(!fs::exists(&counter.home.folder)?);
    }
    Ok(())
}
