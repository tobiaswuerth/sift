use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_engine::call::Wait;
use sift_engine::config::{ModelChoice, Secret, WorkerAt};
use sift_engine::reply::ModelStatus;
use sift_model::package::{Package, Trust};
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::vouched::papers_in;
use sift_testkit::worker::Serving;

use crate::meaning::{fault_of, meant, working};
use crate::rig::{
    PATIENCE, Rig, Tested, abandoned, answered, modelled_ranker, places, resting, searching, settled, status, sync,
};

const NOTES: [(&str, &str); 3] = [
    ("short.md", "amber"),
    ("middle.md", "amber cedar delta ember fjord garnet harbor island juniper"),
    ("long.md", "amber cedar delta ember fjord garnet harbor island juniper kelp lantern"),
];

pub(crate) fn ranker_folder(rig: &Rig) -> Result<(PathBuf, sift_core::hash::ContentHash), Box<dyn std::error::Error>> {
    let folder = packaged(rig.dir.path(), TinyModel::Ranker)?;
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let deadline = Deadline::within(clock.as_ref(), PATIENCE);
    let name = Package::open(&Disk::from(clock), &folder, Trust::Contents, deadline)?.name();
    Ok((folder, name))
}

pub(crate) fn joined(rig: &Rig, folder: &Path, served: &Serving) -> Result<(), Box<dyn std::error::Error>> {
    let worker = WorkerAt { token: Secret::new("tok"), address: served.address.clone() };
    let certificate = papers_in(rig.dir.path())?.certificate;
    rig.configure(|config| {
        config.ranker = ModelChoice::Package(folder.to_path_buf());
        (config.ranker_worker, config.ranker_certificate) = (Some(worker), Some(certificate));
    })
}

#[test]
fn a_failed_ranking_model_is_kept_when_another_setting_changes_and_rebuilt_when_its_worker_does() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &NOTES)?;
    rig.add("notes", &notes)?;
    rig.configure(|config| config.ranker = ModelChoice::Package(rig.dir.path().join("no-ranker")))?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    engine.call(&searching(&["amber"], &[], 4_000))?;
    until(|| status(&engine).is_ok_and(|seen| matches!(seen.ranker, ModelStatus::Failed(_))));
    let ModelStatus::Failed(reason) = status(&engine)?.ranker else { return Err("a failure".into()) };
    rig.configure(|config| config.listen = Some("127.0.0.1:7000".to_owned()))?;
    assert_eq!(status(&engine)?.ranker, ModelStatus::Failed(reason));
    let elsewhere = WorkerAt::parse("tok@127.0.0.1:1")?;
    rig.configure(|config| config.ranker_worker = Some(elsewhere))?;
    assert_eq!(status(&engine)?.ranker, ModelStatus::Unloaded);
    Ok(())
}

#[test]
fn a_search_is_ordered_by_a_ranker_joined_over_a_worker_address_and_a_new_address_starts_it_anew() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &NOTES)?;
    rig.add("notes", &notes)?;
    let (folder, front) = ranker_folder(&rig)?;
    let served = Serving::ranking(front, "tok", "r")?;
    let engine = Arc::new(rig.engine()?);
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    let query = searching(&["amber"], &[], 4_000);
    let before = answered(&engine, &query)?;
    assert_eq!(places(&before), ["notes/short.md:1-1", "notes/middle.md:1-1", "notes/long.md:1-1"]);
    joined(&rig, &folder, &served)?;
    answered(&engine, &query)?;
    modelled_ranker(&engine, |model| matches!(model, ModelStatus::Ready { .. }));
    let after = answered(&engine, &query)?;
    assert_eq!(places(&after).first().copied(), Some("notes/middle.md:1-1"));
    until(|| {
        rig.clock.advance(Duration::from_secs(300));
        resting(&engine);
        status(&engine).is_ok_and(|seen| seen.ranker == ModelStatus::Unloaded)
    });
    let elsewhere = Serving::ranking(front, "tok", "r")?;
    joined(&rig, &folder, &elsewhere)?;
    assert_eq!(status(&engine)?.ranker, ModelStatus::Unloaded);
    abandoned(engine);
    Ok(())
}

#[test]
fn a_package_that_stands_for_the_other_kind_of_model_in_the_settings_fails_with_the_command_that_sets_it() -> Tested {
    let kit = meant()?;
    let (ranker, _name) = ranker_folder(&kit.rig)?;
    kit.rig.configure(|config| {
        config.ranker = config.model.clone();
        config.model = ModelChoice::Package(ranker);
    })?;
    let engine = kit.rig.engine()?;
    let fault = fault_of(&engine)?;
    assert!(fault.contains(": this model ranks and does not encode: set it with `sift ranker FOLDER`"), "{fault}");
    engine.call(&searching(&["amber"], &[], 4_000))?;
    until(|| status(&engine).is_ok_and(|seen| matches!(seen.ranker, ModelStatus::Failed(_))));
    let encodes = "the model did not start: this model encodes and does not rank: set it with `sift model FOLDER`; sift \
                   tries again in 30 s, or at once with `sift sync`";
    assert_eq!(status(&engine)?.ranker, ModelStatus::Failed(encodes.to_owned()));
    Ok(())
}

#[test]
fn a_ranking_model_that_cannot_start_shows_as_failed_and_a_search_says_ranking_was_left_out() -> Tested {
    let kit = meant()?;
    let (engine, _served) = working(&kit)?;
    let (ranker, _name) = ranker_folder(&kit.rig)?;
    kit.rig.configure(|config| config.ranker = ModelChoice::Package(ranker))?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.partial.as_deref(), Some("ranking was left out: the model is still loading"));
    until(|| status(&engine).is_ok_and(|seen| matches!(seen.ranker, ModelStatus::Failed(_))));
    let ModelStatus::Failed(failed) = status(&engine)?.ranker else { return Err("a failure".into()) };
    assert!(failed.contains("a-worker-program-that-does-not-exist"), "{failed}");
    abandoned(engine);
    Ok(())
}
