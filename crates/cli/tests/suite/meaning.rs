use std::fs;

use serde_json::json;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::rig::{Sandbox, Tested, at, configure_runtime, hinted, hits, json, refused, sandbox, sift, text, worker};

pub(crate) fn modelled() -> Result<(Sandbox, String), Box<dyn std::error::Error>> {
    worker()?;
    let kit = sandbox()?;
    let model = packaged(&kit.root, TinyModel::Qwen3)?;
    configure_runtime(&kit.home)?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    Ok((kit, text(&model)))
}

#[test]
fn a_model_is_accepted_with_its_width_and_cleared_again() -> Tested {
    let (kit, model) = modelled()?;
    let set = json(&sift(&kit.home, &["model", &model])?)?;
    assert_eq!(at(&set, "/model"), json!(model));
    assert!(
        at(&set, "/width").as_str().is_some_and(|width| width.parse::<u32>().is_ok_and(|width| width > 0)),
        "{set}"
    );
    assert_eq!(at(&set, "/worker"), json!(null));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/model"), json!("not loaded"));
    let cleared = json(&sift(&kit.home, &["model", "--none"])?)?;
    assert_eq!(at(&cleared, "/model"), json!(null));
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), json!("none"));
    Ok(())
}

#[test]
fn a_folder_that_is_no_model_is_refused_with_the_packages_reason_and_changes_nothing() -> Tested {
    let (kit, model) = modelled()?;
    let empty = kit.root.join("empty");
    fs::create_dir_all(&empty)?;
    let (code, said) = refused(&sift(&kit.home, &["model", &text(&empty)])?);
    assert_eq!(code, Some(1));
    let wanted = "holds no model package, as its package.json is missing: name the folder that `sift-model pack` wrote, \
                  or a model that sift provides by its name";
    assert!(said.starts_with("sift: ") && said.ends_with(wanted), "{said}");
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), json!("none"));
    let (_, absent) = refused(&sift(&kit.home, &["model", &text(&kit.root.join("absent"))])?);
    assert!(absent.starts_with("sift: "), "{absent}");
    sift(&kit.home, &["model", &model])?;
    let again = refused(&sift(&kit.home, &["model", &text(&empty)])?);
    assert_eq!(again.0, Some(1));
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), json!("not loaded"));
    Ok(())
}

#[test]
fn a_sync_with_a_model_encodes_every_passage_and_a_search_answers_by_meaning() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    let passages = at(&synced, "/synced/0/passages");
    assert!(passages.as_u64().is_some_and(|count| count >= 2), "{synced}");
    assert_eq!(at(&synced, "/synced/0/encoded"), passages);
    assert_eq!(at(&synced, "/synced/0/failed"), json!(null));
    let found = json(&sift(&kit.home, &["search", "basalt cedar", "--size", "1000"])?)?;
    assert_eq!(at(&found, "/partial"), json!(null));
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/harbor.md")), "{found}");
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/encoded"), passages);
    assert!(at(&status, "/collections/0/encoder").as_str().is_some_and(|encoder| !encoder.is_empty()), "{status}");
    Ok(())
}

#[test]
fn a_sync_that_waits_for_words_only_still_finds_by_words() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/added"), json!(2));
    let found = json(&sift(&kit.home, &["search", "willow"])?)?;
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/valley.md")), "{found}");
    Ok(())
}

fn ranking(kit: &Sandbox) -> Result<String, Box<dyn std::error::Error>> {
    worker()?;
    let folder = packaged(&kit.root, TinyModel::Ranker)?;
    Ok(text(&folder))
}

#[test]
fn a_ranking_model_is_set_with_ranker_and_cleared_again() -> Tested {
    let (kit, _) = modelled()?;
    let folder = ranking(&kit)?;
    let set = json(&sift(&kit.home, &["ranker", &folder])?)?;
    assert_eq!(at(&set, "/ranker"), json!(folder));
    let cleared = json(&sift(&kit.home, &["ranker", "--none"])?)?;
    assert_eq!(at(&cleared, "/ranker"), json!(null));
    Ok(())
}

#[test]
fn a_model_of_the_other_kind_is_refused_with_the_command_that_takes_it() -> Tested {
    let (kit, model) = modelled()?;
    let folder = ranking(&kit)?;
    let (code, said) = refused(&sift(&kit.home, &["model", &folder])?);
    assert_eq!(code, Some(1));
    assert_eq!(said, hinted("sift: this model ranks and does not encode: set it with `sift ranker FOLDER`", &kit.home));
    let (again, told) = refused(&sift(&kit.home, &["ranker", &model])?);
    assert_eq!(again, Some(1));
    assert_eq!(told, hinted("sift: this model encodes and does not rank: set it with `sift model FOLDER`", &kit.home));
    Ok(())
}

#[test]
fn a_model_may_run_on_a_worker_of_another_machine() -> Tested {
    let (kit, model) = modelled()?;
    let set = json(&sift(&kit.home, &["model", &model, "--worker", "secret@127.0.0.1:7777"])?)?;
    assert_eq!(at(&set, "/worker"), json!("127.0.0.1:7777"));
    Ok(())
}

#[test]
fn a_ranking_model_may_run_on_a_worker_of_another_machine_and_clearing_it_clears_the_worker() -> Tested {
    let (kit, _) = modelled()?;
    let folder = ranking(&kit)?;
    let set = json(&sift(&kit.home, &["ranker", &folder, "--worker", "secret@127.0.0.1:7778"])?)?;
    assert_eq!((at(&set, "/ranker"), at(&set, "/worker")), (json!(folder), json!("127.0.0.1:7778")));
    let cleared = json(&sift(&kit.home, &["ranker", "--none"])?)?;
    assert_eq!((at(&cleared, "/ranker"), at(&cleared, "/worker")), (json!(null), json!(null)));
    let (code, said) = refused(&sift(&kit.home, &["ranker", &folder, "--worker", "nowhere"])?);
    assert_eq!(code, Some(1));
    assert_eq!(said, "sift: `redacted` names no worker: write it as token@host:port");
    let (_, unplaced) = refused(&sift(&kit.home, &["ranker", &folder, "--worker", "secret@nowhere"])?);
    assert_eq!(unplaced, "sift: `nowhere` is no address: write HOST:PORT, as 127.0.0.1:7461");
    let (_, portless) = refused(&sift(&kit.home, &["ranker", &folder, "--worker", "secret@localhost:0"])?);
    assert!(portless.starts_with("sift: `localhost:0` names the port 0, at which nobody answers: "), "{portless}");
    Ok(())
}
